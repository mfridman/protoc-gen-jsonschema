//! Map Protovalidate rules to constraints on emitted ProtoJSON.

mod formats;

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::{
    Generator, Unsupported, ValidationMode, add_constraint, annotate, integer,
    oneof, type_name,
};
use crate::plugin::{
    GenerateError,
    descriptor::{
        FieldDescriptorProto,
        field_descriptor_proto::{Label, Type},
    },
};
use crate::validate::Rules;

impl Generator<'_> {
    pub(super) fn check_unknown(
        &self,
        rules: &Rules,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        for (rule, bytes) in &rules.unknown {
            self.unmapped(
                schema,
                path,
                rule,
                &json!({"encoding":"protobuf/base64","data":bytes}),
            )?;
        }
        Ok(())
    }

    fn unmapped(
        &self,
        schema: &mut Value,
        path: &str,
        rule: &str,
        value: &Value,
    ) -> Result<(), GenerateError> {
        if self.unsupported == Unsupported::Error {
            return Err(GenerateError::new(format!(
                "{path}: cannot map Protovalidate rule {rule}; use unsupported=annotate to retain it as metadata"
            )));
        }
        if !schema.is_object() {
            annotate(schema, "x-protovalidate-unmapped", json!([]));
        }
        let values = schema
            .as_object_mut()
            .expect("annotate wraps non-object schemas")
            .entry("x-protovalidate-unmapped")
            .or_insert_with(|| json!([]));
        values
            .as_array_mut()
            .expect("unmapped rules are stored in an array")
            .push(json!({"rule":rule,"value":value}));
        Ok(())
    }

    pub(super) fn apply_message_rules(
        &self,
        rules: &Rules,
        fields: &BTreeMap<String, String>,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        self.check_unknown(rules, schema, path)?;
        for (key, value) in object(&rules.value)? {
            if key == "oneof" {
                for group in array(value)? {
                    let mut names = Vec::new();
                    for field in array(&group["fields"])? {
                        let name = field.as_str().ok_or_else(|| {
                            GenerateError::new("invalid message oneof field")
                        })?;
                        names.push(
                            fields
                                .get(name)
                                .ok_or_else(|| {
                                    GenerateError::new(format!(
                                        "{path}: unknown message oneof field {name}"
                                    ))
                                })?
                                .clone(),
                        );
                    }
                    if names.is_empty() {
                        return Err(GenerateError::new(format!(
                            "{path}: empty message oneof rule"
                        )));
                    }
                    add_constraint(
                        schema,
                        oneof(&names, group["required"] == true),
                    );
                }
            } else {
                self.unmapped(schema, path, &format!("message.{key}"), value)?;
            }
        }
        Ok(())
    }

    pub(super) fn apply_field_rules(
        &self,
        field: &FieldDescriptorProto,
        rules: &Rules,
        schema: &mut Value,
        path: &str,
        explicit: bool,
    ) -> Result<bool, GenerateError> {
        if rules.value["ignore"] != "IGNORE_ALWAYS" {
            self.check_unknown(rules, schema, path)?;
        }
        self.apply_value(field, &rules.value, schema, path, explicit)
    }

    fn apply_value(
        &self,
        field: &FieldDescriptorProto,
        rules: &Value,
        schema: &mut Value,
        path: &str,
        explicit: bool,
    ) -> Result<bool, GenerateError> {
        let required = rules["required"] == true;
        let ignore = rules["ignore"].as_str().unwrap_or("IGNORE_UNSPECIFIED");
        if ignore == "IGNORE_ALWAYS" {
            *schema = self.field(field, ValidationMode::Disabled)?;
            return Ok(false);
        }
        if type_name(field).ok() == Some("google.protobuf.NullValue")
            && (rules.get("enum").is_some() || required && !explicit)
        {
            self.unmapped(schema, path, "constraints on NullValue", rules)?;
            return Ok(false);
        }
        let original = schema.clone();
        for (kind, value) in object(rules)? {
            match kind.as_str() {
                "required" | "ignore" => {}
                "cel" | "celExpression" => {
                    self.unmapped(schema, path, kind, value)?
                }
                "repeated" => {
                    if field.label != Some(Label::Repeated)
                        || self.map_entry(field).is_some()
                    {
                        return Err(mismatch(path, kind));
                    }
                    for (rule, value) in object(value)? {
                        match rule.as_str() {
                            "minItems" | "maxItems" => add_constraint(
                                schema,
                                json!({rule:count(value)?}),
                            ),
                            "unique" => {
                                let float_kind = match field.r#type {
                                    Some(Type::Float) => Some("float"),
                                    Some(Type::Double) => Some("double"),
                                    _ => None,
                                };
                                let repeated_rules = &rules["repeated"];
                                let finite = float_kind.is_some_and(|kind| {
                                    repeated_rules["items"][kind]["finite"]
                                        == true
                                        && repeated_rules["items"]["ignore"]
                                            != "IGNORE_ALWAYS"
                                });
                                if value == true
                                    && float_kind.is_some()
                                    && !finite
                                {
                                    self.unmapped(
                                        schema,
                                        path,
                                        "repeated.unique for floats without finite items",
                                        value,
                                    )?;
                                } else {
                                    add_constraint(
                                        schema,
                                        json!({"uniqueItems":value}),
                                    );
                                }
                            }
                            "items" => {
                                let mut item = self
                                    .singular(field, ValidationMode::Enabled)?;
                                let mut element = field.clone();
                                element.label = Some(Label::Optional);
                                self.apply_value(
                                    &element,
                                    value,
                                    &mut item,
                                    &format!("{path}[]"),
                                    true,
                                )?;
                                annotate(schema, "items", item);
                            }
                            _ => self.unmapped(
                                schema,
                                path,
                                &format!("repeated.{rule}"),
                                value,
                            )?,
                        }
                    }
                }
                "map" => {
                    let entry = self
                        .map_entry(field)
                        .ok_or_else(|| mismatch(path, kind))?;
                    for (rule, value) in object(value)? {
                        match rule.as_str() {
                            "minPairs" => add_constraint(
                                schema,
                                json!({"minProperties":count(value)?}),
                            ),
                            "maxPairs" => add_constraint(
                                schema,
                                json!({"maxProperties":count(value)?}),
                            ),
                            "keys" | "values" => {
                                let number = if rule == "keys" { 1 } else { 2 };
                                let item = entry
                                    .field
                                    .iter()
                                    .find(|field| field.number == Some(number))
                                    .ok_or_else(|| mismatch(path, rule))?;
                                let item_schema = if rule == "keys" {
                                    self.map_key_rules(
                                        item,
                                        value,
                                        &format!("{path}.keys"),
                                    )?
                                } else {
                                    let mut item_schema = self.singular(
                                        item,
                                        ValidationMode::Enabled,
                                    )?;
                                    self.apply_value(
                                        item,
                                        value,
                                        &mut item_schema,
                                        &format!("{path}.values"),
                                        true,
                                    )?;
                                    item_schema
                                };
                                annotate(
                                    schema,
                                    if rule == "keys" {
                                        "propertyNames"
                                    } else {
                                        "additionalProperties"
                                    },
                                    item_schema,
                                );
                            }
                            _ => self.unmapped(
                                schema,
                                path,
                                &format!("map.{rule}"),
                                value,
                            )?,
                        }
                    }
                }
                kind => {
                    let expected = rule_type(field);
                    if expected != kind || field.label == Some(Label::Repeated)
                    {
                        return Err(mismatch(path, kind));
                    }
                    match kind {
                        "int32" | "sint32" | "sfixed32" | "uint32"
                        | "fixed32" | "int64" | "sint64" | "sfixed64"
                        | "uint64" | "fixed64" => {
                            self.integer_rules(kind, value, schema, path)?
                        }
                        "float" => self.float_rules(
                            &normalize_float32(value),
                            schema,
                            path,
                        )?,
                        "double" => self.float_rules(value, schema, path)?,
                        "string" => self.string_rules(value, schema, path)?,
                        "enum" => {
                            self.enum_rules(field, value, schema, path)?
                        }
                        "bool" => {
                            self.simple_rules(kind, value, schema, path)?
                        }
                        "bytes" => self.bytes_rules(value, schema, path)?,
                        "any" => {
                            for (rule, values) in object(value)? {
                                match rule.as_str() {
                                    "in" => add_constraint(
                                        schema,
                                        json!({"properties":{"@type":{"enum":values}}}),
                                    ),
                                    "notIn" => add_constraint(
                                        schema,
                                        json!({"properties":{"@type":{"not":{"enum":values}}}}),
                                    ),
                                    _ => self.unmapped(
                                        schema,
                                        path,
                                        &format!("any.{rule}"),
                                        values,
                                    )?,
                                }
                            }
                        }
                        "duration" | "timestamp" => {
                            self.simple_rules(kind, value, schema, path)?
                        }
                        _ => self.unmapped(schema, path, kind, value)?,
                    }
                }
            }
        }
        if required && !explicit {
            add_constraint(
                schema,
                json!({"not":{"const": self.default_value(field)?}}),
            );
        }
        match ignore {
            "IGNORE_UNSPECIFIED" => {}
            "IGNORE_IF_ZERO_VALUE" if !explicit => {
                let constrained = schema.take();
                *schema = json!({"anyOf":[{"allOf":[original,{"const":self.default_value(field)?}]},constrained]});
            }
            "IGNORE_IF_ZERO_VALUE" => {}
            other => self.unmapped(schema, path, "ignore", &json!(other))?,
        }
        Ok(required)
    }

    fn map_key_rules(
        &self,
        field: &FieldDescriptorProto,
        value: &Value,
        path: &str,
    ) -> Result<Value, GenerateError> {
        let mut schema = self.map_key(field)?;
        if value["ignore"] == "IGNORE_ALWAYS" {
            return Ok(schema);
        }
        let mut field = field.clone();
        let mut rules = object(value)?.clone();
        let expected = rule_type(&field).to_owned();
        for key in object(value)?.keys() {
            if !matches!(
                key.as_str(),
                "required" | "ignore" | "cel" | "celExpression"
            ) && key != &expected
            {
                return Err(mismatch(path, key));
            }
        }
        let wide = match field.r#type {
            Some(Type::Int32) => Some((Type::Int64, "int64")),
            Some(Type::Sint32) => Some((Type::Sint64, "sint64")),
            Some(Type::Sfixed32) => Some((Type::Sfixed64, "sfixed64")),
            Some(Type::Uint32) => Some((Type::Uint64, "uint64")),
            Some(Type::Fixed32) => Some((Type::Fixed64, "fixed64")),
            _ => None,
        };
        if let Some((kind, name)) = wide {
            field.r#type = Some(kind);
            if let Some(values) = rules.remove(&expected) {
                rules.insert(name.to_owned(), stringify_numbers(&values));
            }
        }
        if let (Some(Type::Bool), Some(values)) =
            (field.r#type, rules.get_mut("bool"))
        {
            for value in values
                .as_object_mut()
                .ok_or_else(|| mismatch(path, "bool"))?
                .values_mut()
            {
                if let Some(values) = value.as_array_mut() {
                    for value in values {
                        *value = json!(value.to_string());
                    }
                } else {
                    *value = json!(value.to_string());
                }
            }
        }
        self.apply_value(
            &field,
            &Value::Object(rules),
            &mut schema,
            path,
            true,
        )?;
        Ok(schema)
    }

    fn bytes_rules(
        &self,
        rules: &Value,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        let mut minimum = 0;
        let mut maximum = None;
        let mut simple = Map::new();
        for (rule, value) in object(rules)? {
            match rule.as_str() {
                "len" => {
                    let count = count(value)?;
                    minimum = minimum.max(count);
                    maximum = Some(maximum.unwrap_or(u64::MAX).min(count));
                }
                "minLen" => minimum = minimum.max(count(value)?),
                "maxLen" => {
                    maximum =
                        Some(maximum.unwrap_or(u64::MAX).min(count(value)?))
                }
                _ => {
                    simple.insert(rule.clone(), value.clone());
                }
            }
        }
        self.simple_rules("bytes", &json!(simple), schema, path)?;
        if minimum == 0 && maximum.is_none() {
            return Ok(());
        }
        if minimum > 1_000_000 || maximum.is_some_and(|value| value > 1_000_000)
        {
            return self.unmapped(
                schema,
                path,
                "bytes length above 1000000",
                rules,
            );
        }
        let mut choices = Vec::new();
        for (remainder, tail) in [
            (0, ""),
            (1, "[A-Za-z0-9+/][AQgw]=="),
            (2, "[A-Za-z0-9+/]{2}[AEIMQUYcgkosw048]="),
        ] {
            if maximum.is_some_and(|value| value < remainder) {
                continue;
            }
            let low = minimum.saturating_sub(remainder).div_ceil(3);
            let high = maximum.map(|value| (value - remainder) / 3);
            if high.is_some_and(|high| low > high) {
                continue;
            }
            let repetitions = match high {
                Some(high) => format!("{{{low},{high}}}"),
                None => format!("{{{low},}}"),
            };
            choices.push(format!("(?:[A-Za-z0-9+/]{{4}}){repetitions}{tail}"));
        }
        if choices.is_empty() {
            add_constraint(schema, json!(false));
        } else {
            add_constraint(
                schema,
                json!({"pattern":format!("^(?:{})(?![\\s\\S])",choices.join("|"))}),
            );
        }
        Ok(())
    }

    fn simple_rules(
        &self,
        kind: &str,
        rules: &Value,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        for (rule, value) in object(rules)? {
            match rule.as_str() {
                "const" => add_constraint(schema, json!({"const":value})),
                "in" => add_constraint(schema, json!({"enum":value})),
                "notIn" => {
                    add_constraint(schema, json!({"not":{"enum":value}}))
                }
                "example" => annotate(schema, "examples", value.clone()),
                _ => self.unmapped(
                    schema,
                    path,
                    &format!("{kind}.{rule}"),
                    value,
                )?,
            }
        }
        Ok(())
    }

    fn enum_rules(
        &self,
        field: &FieldDescriptorProto,
        rules: &Value,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        for (rule, value) in object(rules)? {
            let convert = |value: &Value| {
                self.enum_value(
                    field,
                    value.as_i64().ok_or_else(|| mismatch(path, rule))?,
                )
            };
            match rule.as_str() {
                "definedOnly" if value == true => {
                    add_constraint(schema, self.enum_schema(field, true)?)
                }
                "definedOnly" => {}
                "const" => {
                    add_constraint(schema, json!({"const":convert(value)?}))
                }
                "in" | "notIn" | "example" => {
                    let values: Vec<Value> = array(value)?
                        .iter()
                        .map(convert)
                        .collect::<Result<_, _>>()?;
                    match rule.as_str() {
                        "in" => add_constraint(schema, json!({"enum":values})),
                        "notIn" => add_constraint(
                            schema,
                            json!({"not":{"enum":values}}),
                        ),
                        _ => annotate(schema, "examples", json!(values)),
                    }
                }
                _ => {
                    self.unmapped(schema, path, &format!("enum.{rule}"), value)?
                }
            }
        }
        Ok(())
    }

    fn integer_rules(
        &self,
        kind: &str,
        rules: &Value,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        self.simple_subset(kind, rules, schema, path)?;
        let signed =
            !matches!(kind, "uint32" | "uint64" | "fixed32" | "fixed64");
        let wide = kind.ends_with("64");
        let (minimum, maximum) = match (signed, wide) {
            (true, true) => (i64::MIN as i128, i64::MAX as i128),
            (false, true) => (0, u64::MAX as i128),
            (true, false) => (i32::MIN as i128, i32::MAX as i128),
            (false, false) => (0, u32::MAX as i128),
        };
        let get = |key: &str| -> Result<Option<i128>, GenerateError> {
            rules.get(key).map(parse_integer).transpose()
        };
        let lower = get("gt")?
            .map(|value| (value, value + 1))
            .or(get("gte")?.map(|value| (value, value)));
        let upper = get("lt")?
            .map(|value| (value, value - 1))
            .or(get("lte")?.map(|value| (value, value)));
        let interval = |low: i128, high: i128| {
            if wide {
                integer::schema(low.max(minimum), high.min(maximum))
            } else if low > high {
                json!(false)
            } else {
                json!({"minimum":low.max(minimum) as i64,"maximum":high.min(maximum) as i64})
            }
        };
        if let (Some((raw_low, low)), Some((raw_high, high))) = (lower, upper) {
            if raw_low > raw_high {
                add_constraint(
                    schema,
                    json!({"anyOf":[interval(minimum, high), interval(low, maximum)]}),
                );
            } else {
                add_constraint(schema, interval(low, high));
            }
        } else if lower.is_some() || upper.is_some() {
            add_constraint(
                schema,
                interval(
                    lower.map_or(minimum, |(_, low)| low),
                    upper.map_or(maximum, |(_, high)| high),
                ),
            );
        }
        Ok(())
    }

    fn simple_subset(
        &self,
        kind: &str,
        rules: &Value,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        let subset: Map<String, Value> = object(rules)?
            .iter()
            .filter(|(key, _)| {
                !matches!(key.as_str(), "lt" | "lte" | "gt" | "gte" | "finite")
            })
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        self.simple_rules(kind, &json!(subset), schema, path)
    }

    fn float_rules(
        &self,
        rules: &Value,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        let mut comparable = object(rules)?.clone();
        if comparable.get("const").is_some_and(|value| value == "NaN") {
            add_constraint(schema, json!(false));
            comparable.remove("const");
        }
        for key in ["in", "notIn"] {
            if let Some(values) =
                comparable.get_mut(key).and_then(Value::as_array_mut)
            {
                values.retain(|value| value != "NaN");
                if values.is_empty() {
                    if key == "in" {
                        add_constraint(schema, json!(false));
                    }
                    comparable.remove(key);
                }
            }
        }
        self.simple_subset("float", &Value::Object(comparable), schema, path)?;
        let mut bounds = Map::new();
        let mut specials = vec!["NaN", "Infinity", "-Infinity"];
        if rules["finite"] == true {
            specials.clear();
        }
        let mut lower = None;
        let mut upper = None;
        for (rule, keyword) in [
            ("lt", "exclusiveMaximum"),
            ("lte", "maximum"),
            ("gt", "exclusiveMinimum"),
            ("gte", "minimum"),
        ] {
            if let Some(value) = rules.get(rule) {
                let Some(number) = value.as_f64() else {
                    self.unmapped(
                        schema,
                        path,
                        &format!("float.{rule} with a non-finite bound"),
                        value,
                    )?;
                    continue;
                };
                bounds.insert(keyword.into(), value.clone());
                if rule.starts_with('g') {
                    lower = Some((keyword, number));
                } else {
                    upper = Some((keyword, number));
                }
            }
        }
        let inverted = matches!((lower, upper), (Some((_, low)), Some((_, high))) if low > high);
        if lower.is_some() || upper.is_some() {
            specials.retain(|value| {
                *value != "NaN"
                    && (inverted
                        || (*value != "-Infinity" || lower.is_none())
                            && (*value != "Infinity" || upper.is_none()))
            });
        }
        let finite = if let Some(((low, _), (high, _))) =
            lower.zip(upper).filter(|_| inverted)
        {
            json!({"type":"number", "anyOf":[{low:bounds[low]},{high:bounds[high]}]})
        } else {
            bounds.insert("type".into(), json!("number"));
            json!(bounds)
        };
        add_constraint(
            schema,
            if specials.is_empty() {
                finite
            } else {
                json!({"anyOf":[finite,{"enum":specials}]})
            },
        );
        Ok(())
    }

    fn string_rules(
        &self,
        rules: &Value,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        for (rule, value) in object(rules)? {
            match rule.as_str() {
                "len" => add_constraint(
                    schema,
                    json!({"minLength":count(value)?,"maxLength":count(value)?}),
                ),
                "minLen" => {
                    add_constraint(schema, json!({"minLength":count(value)?}))
                }
                "maxLen" => {
                    add_constraint(schema, json!({"maxLength":count(value)?}))
                }
                "const" => add_constraint(schema, json!({"const":value})),
                "in" => add_constraint(schema, json!({"enum":value})),
                "notIn" => {
                    add_constraint(schema, json!({"not":{"enum":value}}))
                }
                "example" => annotate(schema, "examples", value.clone()),
                "prefix" | "suffix" | "contains" | "notContains" => {
                    let escaped = escape_pattern(
                        value.as_str().ok_or_else(|| mismatch(path, rule))?,
                    );
                    let pattern = match rule.as_str() {
                        "prefix" => format!("^{escaped}"),
                        "suffix" => format!("{escaped}(?![\\s\\S])"),
                        _ => escaped,
                    };
                    add_constraint(
                        schema,
                        if rule == "notContains" {
                            json!({"not":{"pattern":pattern}})
                        } else {
                            json!({"pattern":pattern})
                        },
                    );
                }
                "pattern" => {
                    let pattern =
                        value.as_str().ok_or_else(|| mismatch(path, rule))?;
                    if let Some(translated) = pattern_subset(pattern) {
                        add_constraint(schema, json!({"pattern":translated}));
                    } else {
                        self.unmapped(
                            schema,
                            path,
                            "string.pattern outside the portable subset",
                            value,
                        )?;
                    }
                }
                "uuid" if value == true => add_constraint(
                    schema,
                    json!({"pattern":"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}(?![\\s\\S])"}),
                ),
                "uuid" if value == false => {}
                "email" | "hostname" | "ip" | "ipv4" | "ipv6" => {
                    if value == true {
                        add_constraint(
                            schema,
                            formats::schema(rule).expect(
                                "the match arm contains supported formats",
                            ),
                        );
                    }
                }
                _ => self.unmapped(
                    schema,
                    path,
                    &format!("string.{rule}"),
                    value,
                )?,
            }
        }
        Ok(())
    }
}

fn object(value: &Value) -> Result<&Map<String, Value>, GenerateError> {
    value.as_object().ok_or_else(|| {
        GenerateError::new("Protovalidate rules must be an object")
    })
}
fn array(value: &Value) -> Result<&Vec<Value>, GenerateError> {
    value.as_array().ok_or_else(|| {
        GenerateError::new("Protovalidate rule must be an array")
    })
}
fn count(value: &Value) -> Result<u64, GenerateError> {
    if let Some(value) = value.as_u64() {
        return Ok(value);
    }
    value
        .as_str()
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| GenerateError::new("invalid Protovalidate count"))
}
fn parse_integer(value: &Value) -> Result<i128, GenerateError> {
    value
        .as_str()
        .unwrap_or(&value.to_string())
        .parse()
        .map_err(|_| GenerateError::new("invalid Protovalidate integer"))
}
fn mismatch(path: &str, rule: &str) -> GenerateError {
    GenerateError::new(format!(
        "{path}: Protovalidate rule {rule} does not match the field type"
    ))
}

fn rule_type(field: &FieldDescriptorProto) -> &str {
    match field.r#type {
        Some(Type::Double) => "double",
        Some(Type::Float) => "float",
        Some(Type::Int32) => "int32",
        Some(Type::Int64) => "int64",
        Some(Type::Uint32) => "uint32",
        Some(Type::Uint64) => "uint64",
        Some(Type::Sint32) => "sint32",
        Some(Type::Sint64) => "sint64",
        Some(Type::Fixed32) => "fixed32",
        Some(Type::Fixed64) => "fixed64",
        Some(Type::Sfixed32) => "sfixed32",
        Some(Type::Sfixed64) => "sfixed64",
        Some(Type::Bool) => "bool",
        Some(Type::String) => "string",
        Some(Type::Bytes) => "bytes",
        Some(Type::Enum) => "enum",
        Some(Type::Message) => match type_name(field).unwrap_or("") {
            "google.protobuf.DoubleValue" => "double",
            "google.protobuf.FloatValue" => "float",
            "google.protobuf.Int64Value" => "int64",
            "google.protobuf.UInt64Value" => "uint64",
            "google.protobuf.Int32Value" => "int32",
            "google.protobuf.UInt32Value" => "uint32",
            "google.protobuf.BoolValue" => "bool",
            "google.protobuf.StringValue" => "string",
            "google.protobuf.BytesValue" => "bytes",
            "google.protobuf.Any" => "any",
            "google.protobuf.Timestamp" => "timestamp",
            "google.protobuf.Duration" => "duration",
            "google.protobuf.FieldMask" => "fieldMask",
            _ => "",
        },
        _ => "",
    }
}

fn pattern_subset(pattern: &str) -> Option<String> {
    if pattern.contains("(?")
        || pattern.contains("[:")
        || pattern.contains("&&")
        || pattern.contains("~~")
        || pattern.contains("--")
    {
        return None;
    }
    let mut chars = pattern.chars();
    let mut output = String::new();
    let mut class = false;
    while let Some(ch) = chars.next() {
        match ch {
            '[' => {
                class = true;
                output.push(ch);
            }
            ']' => {
                class = false;
                output.push(ch);
            }
            '.' if !class => output.push_str("[^\\n]"),
            '$' if !class => output.push_str("(?![\\s\\S])"),
            '\\' => {
                let escaped = chars.next()?;
                match escaped {
                    'd' if !class => output.push_str("[0-9]"),
                    'w' if !class => output.push_str("[A-Za-z0-9_]"),
                    's' if !class => output.push_str("[\\t\\n\\f\\r ]"),
                    'n' | 'r' | 't' | 'f' | '\\' | '.' | '+' | '*' | '?'
                    | '(' | ')' | '[' | ']' | '{' | '}' | '^' | '$' | '|'
                    | '-' => {
                        output.push('\\');
                        output.push(escaped);
                    }
                    _ => return None,
                }
            }
            _ => output.push(ch),
        }
    }
    regex::Regex::new(pattern).ok()?;
    Some(output)
}

fn normalize_float32(value: &Value) -> Value {
    match value {
        Value::Number(number) => {
            let number =
                number.as_f64().expect("decoded numeric rules fit in f64");
            // Buffa serializes float rules through f64. Recover the shortest
            // f32 representation used by ProtoJSON before adding constraints.
            serde_json::from_str(&(number as f32).to_string())
                .expect("finite decoded float rules produce JSON numbers")
        }
        Value::Array(values) => {
            Value::Array(values.iter().map(normalize_float32).collect())
        }
        Value::Object(object) => Value::Object(
            object
                .iter()
                .map(|(key, value)| (key.clone(), normalize_float32(value)))
                .collect(),
        ),
        value => value.clone(),
    }
}

fn stringify_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => json!(number.to_string()),
        Value::Array(values) => {
            Value::Array(values.iter().map(stringify_numbers).collect())
        }
        Value::Object(object) => Value::Object(
            object
                .iter()
                .map(|(key, value)| (key.clone(), stringify_numbers(value)))
                .collect(),
        ),
        value => value.clone(),
    }
}

fn escape_pattern(value: &str) -> String {
    let mut escaped = String::new();
    for ch in value.chars() {
        if ".*+?^${}()|[]\\".contains(ch) {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}
