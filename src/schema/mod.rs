//! JSON Schema Draft 2020-12 for emitted ProtoJSON.

mod edition;
mod index;
mod integer;
mod protovalidate;
#[cfg(test)]
mod upstream;
mod well_known;

use std::collections::{BTreeMap, BTreeSet};

use buffa_descriptor::features::{self, EnumType, FieldPresence};
use serde_json::{Map, Value, json};

use crate::plugin::descriptor::{
    DescriptorProto, Edition, FieldDescriptorProto, field_descriptor_proto,
};
use crate::plugin::{GenerateError, Request, Response};
use crate::validate;
use index::{Index, MessageInfo};

/// Policy for validation rules that JSON Schema cannot enforce.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Unsupported {
    #[default]
    Error,
    Annotate,
}

/// Generate schemas for all non-map messages in the requested files.
///
/// The parameter accepts `unsupported=error` (default) or `unsupported=annotate`.
/// Each output file contains a root reference and all reachable definitions.
///
/// # Errors
///
/// Returns an error for invalid descriptors, unsupported syntax, or unmapped rules.
/// Annotation mode retains unmapped rules as metadata instead.
pub fn generate(request: &Request) -> Result<Response, GenerateError> {
    let unsupported = match request.parameter().unwrap_or("") {
        "" | "unsupported=error" => Unsupported::Error,
        "unsupported=annotate" => Unsupported::Annotate,
        parameter => {
            return Err(GenerateError::new(format!(
                "unknown parameter: {parameter}; expected unsupported=error or unsupported=annotate"
            )));
        }
    };
    for file in request.files_to_generate() {
        edition::check_syntax(file)?;
    }
    let index = Index::new(request)?;
    let generator = Generator { index: &index, unsupported };
    let targets: BTreeSet<_> =
        request.raw().file_to_generate.iter().map(String::as_str).collect();
    let mut response = Response::default();
    response.support_proto3_optional();
    response.support_edition_numbers(
        Edition::Edition2023 as i32,
        edition::EDITION_2026,
    );
    for (name, info) in &index.messages {
        if info.descriptor.options.map_entry.unwrap_or(false)
            || !targets.contains(info.file.name.as_deref().unwrap_or_default())
        {
            continue;
        }
        let schema = generator.document(name)?;
        let mut content = serde_json::to_string_pretty(&schema)
            .map_err(|e| GenerateError::new(e.to_string()))?;
        content.push('\n');
        response.add_file(format!("{name}.schema.json"), content);
    }
    Ok(response)
}

struct Generator<'a> {
    index: &'a Index<'a>,
    unsupported: Unsupported,
}

struct Property {
    schema: Value,
    required: bool,
}

/// Whether a definition enforces Protovalidate rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum ValidationMode {
    Enabled,
    Disabled,
}

/// A message can need both validated and ignored definitions in one document.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Definition {
    name: String,
    validation: ValidationMode,
}

impl Definition {
    fn key(&self) -> String {
        match self.validation {
            ValidationMode::Enabled => self.name.clone(),
            ValidationMode::Disabled => format!("{}:unvalidated", self.name),
        }
    }

    fn reference(&self) -> String {
        format!("#/$defs/{}", self.key())
    }

    fn from_reference(reference: &str) -> Option<Self> {
        let key = reference.strip_prefix("#/$defs/")?;
        let (name, validation) = match key.strip_suffix(":unvalidated") {
            Some(name) => (name, ValidationMode::Disabled),
            None => (key, ValidationMode::Enabled),
        };
        Some(Self { name: name.to_owned(), validation })
    }
}

impl<'a> Generator<'a> {
    fn document(&self, name: &str) -> Result<Value, GenerateError> {
        let root = Definition {
            name: name.to_owned(),
            validation: ValidationMode::Enabled,
        };
        let mut pending = BTreeSet::from([root.clone()]);
        let mut definitions = Map::new();
        while let Some(definition) = pending.pop_first() {
            let key = definition.key();
            if definitions.contains_key(&key) {
                continue;
            }
            let schema = self.message(&definition)?;
            // Rules can replace a reference when IGNORE_ALWAYS applies.
            // Collect dependencies only after all rules have been applied.
            collect_references(&schema, &mut pending);
            definitions.insert(key, schema);
        }
        Ok(json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$ref": root.reference(),
            "$defs": definitions,
        }))
    }

    fn message(&self, definition: &Definition) -> Result<Value, GenerateError> {
        let name = definition.name.as_str();
        let validation = definition.validation;
        if let Some(schema) = well_known::schema(name) {
            return Ok(schema);
        }
        let info = self.index.messages.get(name).ok_or_else(|| {
            GenerateError::new(format!("unresolved message: {name}"))
        })?;
        edition::check_syntax(info.file)?;
        let descriptor = info.descriptor;
        if !descriptor.extension.is_empty()
            || !descriptor.extension_range.is_empty()
        {
            return Err(GenerateError::new(format!(
                "{name}: message extensions have no ProtoJSON mapping"
            )));
        }
        let rules = validate::message_rules(&*descriptor.options)?;
        let mut properties = Map::new();
        let mut required_fields = Vec::new();
        let mut groups: BTreeMap<usize, Vec<String>> = BTreeMap::new();
        let mut field_names = BTreeMap::new();
        for (i, field) in descriptor.field.iter().enumerate() {
            let proto_name = field.name.as_deref().ok_or_else(|| {
                GenerateError::new(format!("{name}: unnamed field"))
            })?;
            let field_name = field
                .json_name
                .clone()
                .unwrap_or_else(|| json_name(proto_name));
            if properties.contains_key(&field_name) {
                return Err(GenerateError::new(format!(
                    "{name}: duplicate JSON name {field_name}"
                )));
            }
            field_names.insert(proto_name.to_owned(), field_name.clone());
            if let Some(oneof) = field.oneof_index {
                let oneof = usize::try_from(oneof)
                    .ok()
                    .filter(|&i| i < descriptor.oneof_decl.len())
                    .ok_or_else(|| {
                        GenerateError::new(format!(
                            "{name}.{proto_name}: invalid oneof index"
                        ))
                    })?;
                if !field.proto3_optional.unwrap_or(false) {
                    groups.entry(oneof).or_default().push(field_name.clone());
                }
            }
            let path = format!("{name}.{proto_name}");
            let Property { mut schema, required } =
                self.property(info, field, validation, &rules.value, &path)?;
            if required {
                required_fields.push(field_name.clone());
            }
            let mut source_path = info.path.clone();
            source_path.extend([2, i as i32]);
            if let Some(description) =
                index::description(info.file, &source_path)
            {
                annotate(&mut schema, "description", json!(description));
            }
            if field.options.deprecated == Some(true) {
                annotate(&mut schema, "deprecated", json!(true));
            }
            properties.insert(field_name, schema);
        }
        let mut schema = json!({"type":"object", "properties":properties, "additionalProperties":false});
        if !required_fields.is_empty() {
            schema["required"] = json!(required_fields);
        }
        for (i, names) in groups {
            let rule =
                validate::oneof_rules(&*descriptor.oneof_decl[i].options)?;
            if validation == ValidationMode::Enabled {
                self.check_unknown(&rule, &mut schema, name)?;
            }
            add_constraint(
                &mut schema,
                oneof(
                    &names,
                    validation == ValidationMode::Enabled
                        && rule.value.required == Some(true),
                ),
            );
        }
        if validation == ValidationMode::Enabled {
            self.apply_message_rules(&rules, &field_names, &mut schema, name)?;
        }
        if let Some(description) = index::description(info.file, &info.path) {
            schema["description"] = json!(description);
        }
        if descriptor.options.deprecated == Some(true) {
            schema["deprecated"] = json!(true);
        }
        Ok(schema)
    }

    fn property(
        &self,
        info: &MessageInfo<'_>,
        field: &FieldDescriptorProto,
        validation: ValidationMode,
        message: &validate::MessageRules,
        path: &str,
    ) -> Result<Property, GenerateError> {
        let mut schema = self.field(field, validation)?;
        let mut rules = validate::field_rules(&*field.options)?;
        let presence = field_presence(info, field);
        if validation == ValidationMode::Disabled || rules.is_empty() {
            return Ok(Property {
                schema,
                required: presence == FieldPresence::LegacyRequired,
            });
        }
        // A message oneof ignores unset members unless the field overrides it.
        if rules.value.ignore.is_none()
            && message.oneof.iter().any(|group| {
                group
                    .fields
                    .iter()
                    .any(|name| Some(name) == field.name.as_ref())
            })
        {
            rules.value.ignore = Some(validate::Ignore::IfZeroValue);
        }
        let required_by_rule =
            self.apply_field_rules(field, &rules, &mut schema, path, presence)?;
        let required = match presence {
            FieldPresence::LegacyRequired => true,
            // An omitted implicit field has its default value.
            FieldPresence::Implicit if !required_by_rule => {
                !accepts_default(&schema, &self.default_value(field)?, path)?
            }
            _ => required_by_rule,
        };
        Ok(Property { schema, required })
    }

    fn field(
        &self,
        field: &FieldDescriptorProto,
        validation: ValidationMode,
    ) -> Result<Value, GenerateError> {
        if field.label == Some(field_descriptor_proto::Label::Repeated) {
            if let Some(entry) = self.map_entry(field) {
                let key = entry
                    .field
                    .iter()
                    .find(|f| f.number == Some(1))
                    .ok_or_else(|| {
                        GenerateError::new("map entry has no key")
                    })?;
                let value = entry
                    .field
                    .iter()
                    .find(|f| f.number == Some(2))
                    .ok_or_else(|| {
                        GenerateError::new("map entry has no value")
                    })?;
                let key_schema = self.map_key(key)?;
                let value_schema = self.singular(value, validation)?;
                return Ok(
                    json!({"type":"object", "propertyNames":key_schema, "additionalProperties":value_schema}),
                );
            }
            return Ok(
                json!({"type":"array", "items":self.singular(field, validation)?}),
            );
        }
        self.singular(field, validation)
    }

    fn singular(
        &self,
        field: &FieldDescriptorProto,
        validation: ValidationMode,
    ) -> Result<Value, GenerateError> {
        use field_descriptor_proto::Type;
        Ok(
            match field
                .r#type
                .ok_or_else(|| GenerateError::new("field has no type"))?
            {
                Type::Double | Type::Float => well_known::float(),
                Type::Int32 | Type::Sint32 | Type::Sfixed32 => {
                    json!({"type":"integer", "minimum":i32::MIN, "maximum":i32::MAX})
                }
                Type::Uint32 | Type::Fixed32 => {
                    json!({"type":"integer", "minimum":0, "maximum":u32::MAX})
                }
                Type::Int64 | Type::Sint64 | Type::Sfixed64 => {
                    integer::schema(i64::MIN as i128, i64::MAX as i128)
                }
                Type::Uint64 | Type::Fixed64 => {
                    integer::schema(0, u64::MAX as i128)
                }
                Type::Bool => json!({"type":"boolean"}),
                Type::String => json!({"type":"string"}),
                Type::Bytes => well_known::bytes(),
                Type::Enum => self.enum_schema(field, false)?,
                Type::Message => {
                    let name = type_name(field)?;
                    if let Some(schema) = well_known::schema(name) {
                        schema
                    } else {
                        if !self.index.messages.contains_key(name) {
                            return Err(GenerateError::new(format!(
                                "unresolved message: {name}"
                            )));
                        }
                        let definition =
                            Definition { name: name.to_owned(), validation };
                        json!({"$ref": definition.reference()})
                    }
                }
                Type::Group => {
                    return Err(GenerateError::new(
                        "proto2 groups are not supported",
                    ));
                }
            },
        )
    }

    fn enum_schema(
        &self,
        field: &FieldDescriptorProto,
        defined_only: bool,
    ) -> Result<Value, GenerateError> {
        let name = type_name(field)?;
        if name == "google.protobuf.NullValue" {
            return Ok(json!({"type":"null"}));
        }
        let info = self.index.enums.get(name).ok_or_else(|| {
            GenerateError::new(format!("unresolved enum: {name}"))
        })?;
        let mut numbers = BTreeSet::new();
        let mut names = Vec::new();
        for value in &info.descriptor.value {
            if numbers.insert(value.number.unwrap_or(0)) {
                names.push(edition::enum_json_name(value)?);
            }
        }
        if defined_only || info.features.enum_type == EnumType::Closed {
            return Ok(json!({"enum":names}));
        }
        Ok(
            json!({"anyOf":[{"enum":names},{"type":"integer","minimum":i32::MIN,"maximum":i32::MAX,"not":{"enum":numbers}}]}),
        )
    }

    fn enum_value(
        &self,
        field: &FieldDescriptorProto,
        number: i64,
    ) -> Result<Value, GenerateError> {
        if type_name(field)? == "google.protobuf.NullValue" {
            return Ok(Value::Null);
        }
        let info = self
            .index
            .enums
            .get(type_name(field)?)
            .ok_or_else(|| GenerateError::new("unresolved enum"))?;
        match info
            .descriptor
            .value
            .iter()
            .find(|value| i64::from(value.number.unwrap_or(0)) == number)
        {
            Some(value) => {
                Ok(Value::String(edition::enum_json_name(value)?.into_owned()))
            }
            None => Ok(json!(number)),
        }
    }

    fn map_entry(
        &self,
        field: &FieldDescriptorProto,
    ) -> Option<&'a DescriptorProto> {
        self.index
            .messages
            .get(field.type_name.as_deref()?.trim_start_matches('.'))
            .filter(|info| info.descriptor.options.map_entry == Some(true))
            .map(|info| info.descriptor)
    }

    fn map_key(
        &self,
        key: &FieldDescriptorProto,
    ) -> Result<Value, GenerateError> {
        use field_descriptor_proto::Type;
        Ok(match key.r#type {
            Some(Type::String) => json!({"type":"string"}),
            Some(Type::Bool) => json!({"enum":["false","true"]}),
            Some(Type::Int32 | Type::Sint32 | Type::Sfixed32) => {
                integer::schema(i32::MIN as i128, i32::MAX as i128)
            }
            Some(Type::Uint32 | Type::Fixed32) => {
                integer::schema(0, u32::MAX as i128)
            }
            Some(Type::Int64 | Type::Sint64 | Type::Sfixed64) => {
                integer::schema(i64::MIN as i128, i64::MAX as i128)
            }
            Some(Type::Uint64 | Type::Fixed64) => {
                integer::schema(0, u64::MAX as i128)
            }
            _ => return Err(GenerateError::new("invalid map key type")),
        })
    }

    fn default_value(
        &self,
        field: &FieldDescriptorProto,
    ) -> Result<Value, GenerateError> {
        if field.label == Some(field_descriptor_proto::Label::Repeated) {
            return Ok(if self.map_entry(field).is_some() {
                json!({})
            } else {
                json!([])
            });
        }
        self.singular_default(field)
    }

    fn singular_default(
        &self,
        field: &FieldDescriptorProto,
    ) -> Result<Value, GenerateError> {
        use field_descriptor_proto::Type;
        Ok(match field.r#type {
            Some(Type::String | Type::Bytes) => json!(""),
            Some(Type::Bool) => json!(false),
            Some(
                Type::Int64
                | Type::Sint64
                | Type::Sfixed64
                | Type::Uint64
                | Type::Fixed64,
            ) => {
                json!("0")
            }
            Some(Type::Enum) => self.enum_value(field, 0)?,
            Some(Type::Message | Type::Group) => Value::Null,
            _ => json!(0),
        })
    }
}

fn accepts_default(
    schema: &Value,
    default: &Value,
    path: &str,
) -> Result<bool, GenerateError> {
    let mut schema = schema.clone();
    remove_references(&mut schema);
    let validator = jsonschema::options()
        .should_validate_formats(true)
        .build(&schema)
        .map_err(|error| {
            GenerateError::new(format!(
                "{path}: invalid generated constraint: {error}"
            ))
        })?;
    Ok(validator.is_valid(default))
}

fn field_presence(
    info: &MessageInfo<'_>,
    field: &FieldDescriptorProto,
) -> FieldPresence {
    let parent = field
        .oneof_index
        .and_then(|index| usize::try_from(index).ok())
        .and_then(|index| info.descriptor.oneof_decl.get(index))
        .map(|oneof| {
            features::resolve_child(
                &info.features,
                features::oneof_features(oneof),
            )
        })
        .unwrap_or(info.features);
    let features =
        features::resolve_child(&parent, features::field_features(field));
    if features.field_presence == FieldPresence::LegacyRequired {
        return FieldPresence::LegacyRequired;
    }
    if field.label == Some(field_descriptor_proto::Label::Repeated) {
        return FieldPresence::Implicit;
    }
    if field.proto3_optional.unwrap_or(false)
        || field.oneof_index.is_some()
        || field.r#type == Some(field_descriptor_proto::Type::Message)
    {
        return FieldPresence::Explicit;
    }
    features.field_presence
}

fn type_name(field: &FieldDescriptorProto) -> Result<&str, GenerateError> {
    field
        .type_name
        .as_deref()
        .map(|name| name.trim_start_matches('.'))
        .filter(|name| !name.is_empty())
        .ok_or_else(|| {
            GenerateError::new("message or enum field has no type name")
        })
}

fn oneof(names: &[String], required: bool) -> Value {
    let mut choices: Vec<_> =
        names.iter().map(|name| json!({"required":[name]})).collect();
    if !required {
        choices.push(json!({"not":{"anyOf": choices.clone()}}));
    }
    json!({"oneOf": choices})
}

fn add_constraint(schema: &mut Value, constraint: Value) {
    if !schema.is_object() {
        *schema = json!({"allOf":[schema.take()]});
    }
    schema
        .as_object_mut()
        .expect("non-object schemas were wrapped in allOf")
        .entry("allOf")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .expect("the generator always emits allOf as an array")
        .push(constraint);
}

fn annotate(schema: &mut Value, name: &str, value: Value) {
    if !schema.is_object() {
        *schema = json!({"allOf":[schema.take()]});
    }
    schema[name] = value;
}

fn json_name(name: &str) -> String {
    let mut result = String::new();
    let mut uppercase = false;
    for ch in name.chars() {
        if ch == '_' {
            uppercase = true;
        } else {
            result.push(if uppercase { ch.to_ascii_uppercase() } else { ch });
            uppercase = false;
        }
    }
    result
}

fn collect_references(value: &Value, pending: &mut BTreeSet<Definition>) {
    match value {
        Value::Object(object) => {
            if let Some(definition) = object
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(Definition::from_reference)
            {
                pending.insert(definition);
            }
            for value in object.values() {
                collect_references(value, pending);
            }
        }
        Value::Array(values) => {
            for value in values {
                collect_references(value, pending);
            }
        }
        _ => {}
    }
}

fn remove_references(value: &mut Value) {
    match value {
        Value::Object(object) => {
            object.remove("$ref");
            for value in object.values_mut() {
                remove_references(value);
            }
        }
        Value::Array(values) => {
            for value in values {
                remove_references(value);
            }
        }
        _ => {}
    }
}
