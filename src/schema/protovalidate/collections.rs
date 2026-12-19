//! Translate repeated fields and maps, including constraints on their elements.

use serde_json::{Value, json};

use super::{
    FieldDescriptorProto, FieldRules, GenerateError, Generator, Ignore, Label,
    RuleType, ScalarTarget, Type, ValidationMode, add_constraint, annotate,
    mismatch,
};
use crate::validate::{MapRules, RepeatedRules};

impl Generator<'_> {
    pub(super) fn repeated_rules(
        &self,
        field: &FieldDescriptorProto,
        rules: &RepeatedRules,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        if field.label != Some(Label::Repeated)
            || self.map_entry(field).is_some()
        {
            return Err(mismatch(path, "repeated"));
        }
        if let Some(items) = rules.items.as_option() {
            let item = self.item_schema(field, items, &format!("{path}[]"))?;
            annotate(schema, "items", item);
        }
        if let Some(max) = rules.max_items {
            add_constraint(schema, json!({"maxItems":max}));
        }
        if let Some(min) = rules.min_items {
            add_constraint(schema, json!({"minItems":min}));
        }
        if let Some(unique) = rules.unique {
            if unique && permits_nan(field, &rules.items) {
                self.unmapped(
                    schema,
                    path,
                    "repeated.unique for floats without finite items",
                    &json!(unique),
                )?;
            } else {
                add_constraint(schema, json!({"uniqueItems":unique}));
            }
        }
        Ok(())
    }

    pub(super) fn map_rules(
        &self,
        field: &FieldDescriptorProto,
        rules: &MapRules,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        let entry =
            self.map_entry(field).ok_or_else(|| mismatch(path, "map"))?;
        if let Some(keys) = rules.keys.as_option() {
            let key = entry
                .field
                .iter()
                .find(|f| f.number == Some(1))
                .ok_or_else(|| mismatch(path, "keys"))?;
            let mut key_schema = self.map_key(key)?;
            if keys.ignore != Some(Ignore::Always) {
                self.scalar_rules(
                    key,
                    keys,
                    ScalarTarget::MapKey,
                    &mut key_schema,
                    &format!("{path}.keys"),
                )?;
            }
            annotate(schema, "propertyNames", key_schema);
        }
        if let Some(max) = rules.max_pairs {
            add_constraint(schema, json!({"maxProperties":max}));
        }
        if let Some(min) = rules.min_pairs {
            add_constraint(schema, json!({"minProperties":min}));
        }
        if let Some(values) = rules.values.as_option() {
            let value = entry
                .field
                .iter()
                .find(|f| f.number == Some(2))
                .ok_or_else(|| mismatch(path, "values"))?;
            let item =
                self.item_schema(value, values, &format!("{path}.values"))?;
            annotate(schema, "additionalProperties", item);
        }
        Ok(())
    }

    fn item_schema(
        &self,
        field: &FieldDescriptorProto,
        rules: &FieldRules,
        path: &str,
    ) -> Result<Value, GenerateError> {
        if rules.ignore == Some(Ignore::Always) {
            return self.singular(field, ValidationMode::Disabled);
        }
        let mut schema = self.singular(field, ValidationMode::Enabled)?;
        if !self.unmapped_null(field, rules, false, &mut schema, path)? {
            self.scalar_rules(
                field,
                rules,
                ScalarTarget::Element,
                &mut schema,
                path,
            )?;
        }
        Ok(schema)
    }

    pub(super) fn map_key_rules(
        &self,
        kind: &str,
        rules: &Value,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        // JSON object keys are strings, including 32-bit integers and booleans.
        match kind {
            "string" => self.string_rules(rules, schema, path),
            "bool" => self.simple_rules(
                kind,
                &stringify_key_values(rules),
                schema,
                path,
            ),
            "int32" | "sint32" | "sfixed32" => self.integer_rules(
                "int64",
                &stringify_key_values(rules),
                schema,
                path,
            ),
            "uint32" | "fixed32" => self.integer_rules(
                "uint64",
                &stringify_key_values(rules),
                schema,
                path,
            ),
            _ => self.integer_rules(kind, rules, schema, path),
        }
    }
}

// Protovalidate permits duplicate NaNs. JSON Schema compares their string values.
fn permits_nan(field: &FieldDescriptorProto, items: &FieldRules) -> bool {
    match (field.r#type, &items.r#type) {
        (Some(Type::Float), Some(RuleType::Float(rules))) => {
            items.ignore == Some(Ignore::Always) || rules.finite != Some(true)
        }
        (Some(Type::Double), Some(RuleType::Double(rules))) => {
            items.ignore == Some(Ignore::Always) || rules.finite != Some(true)
        }
        (Some(Type::Float | Type::Double), _) => true,
        _ => false,
    }
}

fn stringify_key_values(value: &Value) -> Value {
    match value {
        Value::Number(_) | Value::Bool(_) => json!(value.to_string()),
        Value::Array(values) => {
            Value::Array(values.iter().map(stringify_key_values).collect())
        }
        Value::Object(object) => Value::Object(
            object
                .iter()
                .map(|(key, value)| (key.clone(), stringify_key_values(value)))
                .collect(),
        ),
        value => value.clone(),
    }
}
