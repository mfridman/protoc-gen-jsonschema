//! Map Protovalidate rules to constraints on emitted ProtoJSON.

mod collections;
mod formats;

use std::collections::BTreeMap;

use buffa_descriptor::features::FieldPresence;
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
use crate::validate::{
    FieldRules, Ignore, MessageRules, Rule, RuleType, Rules,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScalarTarget {
    Field,
    Element,
    MapKey,
}

fn to_json(value: impl serde::Serialize) -> Result<Value, GenerateError> {
    serde_json::to_value(value)
        .map_err(|error| GenerateError::new(error.to_string()))
}

impl Generator<'_> {
    pub(super) fn check_unknown<T>(
        &self,
        rules: &Rules<T>,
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
        rules: &Rules<MessageRules>,
        fields: &BTreeMap<String, String>,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        self.check_unknown(rules, schema, path)?;
        let rules = &rules.value;
        self.cel_rules(
            &rules.cel,
            &rules.cel_expression,
            "message.",
            schema,
            path,
        )?;
        for group in &rules.oneof {
            if group.fields.is_empty() {
                // Preserve the diagnostic for a missing list of field names.
                return Err(GenerateError::new(
                    "Protovalidate rule must be an array",
                ));
            }
            let names = group
                .fields
                .iter()
                .map(|name| {
                    fields.get(name).cloned().ok_or_else(|| {
                        GenerateError::new(format!(
                            "{path}: unknown message oneof field {name}"
                        ))
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            add_constraint(schema, oneof(&names, group.required == Some(true)));
        }
        Ok(())
    }

    fn cel_rules(
        &self,
        cel: &[Rule],
        expressions: &[String],
        prefix: &str,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        if !cel.is_empty() {
            self.unmapped(
                schema,
                path,
                &format!("{prefix}cel"),
                &to_json(cel)?,
            )?;
        }
        if !expressions.is_empty() {
            self.unmapped(
                schema,
                path,
                &format!("{prefix}celExpression"),
                &json!(expressions),
            )?;
        }
        Ok(())
    }

    pub(super) fn apply_field_rules(
        &self,
        field: &FieldDescriptorProto,
        rules: &Rules<FieldRules>,
        schema: &mut Value,
        path: &str,
        presence: FieldPresence,
    ) -> Result<bool, GenerateError> {
        let implicit = presence == FieldPresence::Implicit;
        self.check_unknown(rules, schema, path)?;
        let rules = &rules.value;
        if rules.ignore == Some(Ignore::Always) {
            *schema = self.field(field, ValidationMode::Disabled)?;
            return Ok(false);
        }
        let required = rules.required == Some(true);
        if self.unmapped_null(
            field,
            rules,
            required && implicit,
            schema,
            path,
        )? {
            return Ok(false);
        }
        let original = (implicit && rules.ignore == Some(Ignore::IfZeroValue))
            .then(|| schema.clone());
        self.apply_constraints(field, rules, schema, path)?;
        if required && implicit {
            add_constraint(
                schema,
                json!({"not":{"const": self.default_value(field)?}}),
            );
        }
        if let Some(original) = original {
            let default = self.default_value(field)?;
            let constrained = schema.take();
            *schema = json!({"anyOf":[{"allOf":[original,{"const":default}]},constrained]});
        }
        Ok(required)
    }

    fn unmapped_null(
        &self,
        field: &FieldDescriptorProto,
        rules: &FieldRules,
        reject_default: bool,
        schema: &mut Value,
        path: &str,
    ) -> Result<bool, GenerateError> {
        if !(reject_default || matches!(rules.r#type, Some(RuleType::Enum(_))))
            || type_name(field).ok() != Some("google.protobuf.NullValue")
        {
            return Ok(false);
        }
        self.unmapped(
            schema,
            path,
            "constraints on NullValue",
            &to_json(rules)?,
        )?;
        Ok(true)
    }

    fn apply_constraints(
        &self,
        field: &FieldDescriptorProto,
        rules: &FieldRules,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        if matches!(
            rules.r#type,
            Some(RuleType::Repeated(_) | RuleType::Map(_))
        ) {
            self.cel_rules(
                &rules.cel,
                &rules.cel_expression,
                "",
                schema,
                path,
            )?;
        }
        match &rules.r#type {
            Some(RuleType::Repeated(repeated)) => {
                self.repeated_rules(field, repeated, schema, path)
            }
            Some(RuleType::Map(map)) => {
                self.map_rules(field, map, schema, path)
            }
            _ => self.scalar_rules(
                field,
                rules,
                ScalarTarget::Field,
                schema,
                path,
            ),
        }
    }

    fn scalar_rules(
        &self,
        field: &FieldDescriptorProto,
        rules: &FieldRules,
        target: ScalarTarget,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        // Keep the ProtoJSON representation for scalar bounds and annotations.
        for (kind, value) in object(&to_json(rules)?)? {
            match kind.as_str() {
                "required" | "ignore" => continue,
                "cel" | "celExpression" => {
                    self.unmapped(schema, path, kind, value)?;
                    continue;
                }
                _ => {}
            }
            if rule_type(field) != kind
                || (target == ScalarTarget::Field
                    && field.label == Some(Label::Repeated))
            {
                return Err(mismatch(path, kind));
            }
            if target == ScalarTarget::MapKey {
                self.map_key_rules(kind, value, schema, path)?;
            } else {
                self.scalar_constraint(field, kind, value, schema, path)?;
            }
        }
        if target != ScalarTarget::Field
            && rules.ignore == Some(Ignore::IfZeroValue)
            && field.r#type != Some(Type::Message)
        {
            let mut zero = self.singular_default(field)?;
            if target == ScalarTarget::MapKey && !zero.is_string() {
                zero = json!(zero.to_string());
            }
            *schema = json!({"anyOf":[{"const":zero}, schema.take()]});
        }
        Ok(())
    }

    fn scalar_constraint(
        &self,
        field: &FieldDescriptorProto,
        kind: &str,
        value: &Value,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        match kind {
            "int32" | "sint32" | "sfixed32" | "uint32" | "fixed32"
            | "int64" | "sint64" | "sfixed64" | "uint64" | "fixed64" => {
                self.integer_rules(kind, value, schema, path)
            }
            "float" => {
                self.float_rules(&normalize_float32(value), schema, path)
            }
            "double" => self.float_rules(value, schema, path),
            "string" => self.string_rules(value, schema, path),
            "enum" => self.enum_rules(field, value, schema, path),
            "bool" | "duration" | "timestamp" => {
                self.simple_rules(kind, value, schema, path)
            }
            "bytes" => self.bytes_rules(value, schema, path),
            "any" => self.any_rules(value, schema, path),
            _ => self.unmapped(schema, path, kind, value),
        }
    }

    fn any_rules(
        &self,
        rules: &Value,
        schema: &mut Value,
        path: &str,
    ) -> Result<(), GenerateError> {
        for (rule, values) in object(rules)? {
            let constraint = match rule.as_str() {
                "in" => json!({"enum":values}),
                "notIn" => json!({"not":{"enum":values}}),
                _ => {
                    self.unmapped(
                        schema,
                        path,
                        &format!("any.{rule}"),
                        values,
                    )?;
                    continue;
                }
            };
            add_constraint(schema, json!({"properties":{"@type":constraint}}));
        }
        Ok(())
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
fn array(value: &Value) -> Result<&[Value], GenerateError> {
    value.as_array().map(Vec::as_slice).ok_or_else(|| {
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
