//! Decode Protovalidate options and retain unknown rule bytes.

#[allow(
    clippy::all,
    dead_code,
    missing_docs,
    unused_imports,
    non_camel_case_types
)]
mod generated {
    include!("generated/buf.validate.rs");
}

use base64::Engine;
use buffa::{ExtensionSet, Message, UnknownFieldData};
pub(crate) use generated::{
    FieldRules, Ignore, MapRules, MessageRules, OneofRules, RepeatedRules,
    Rule, field_rules::Type as RuleType,
};

use crate::plugin::GenerateError;

pub(crate) struct Rules<T> {
    pub value: T,
    pub unknown: Vec<(String, String)>,
}

impl Rules<FieldRules> {
    pub fn is_empty(&self) -> bool {
        self.unknown.is_empty() && self.value == FieldRules::default()
    }
}

fn decode<T: Message + Default>(
    options: &impl ExtensionSet,
) -> Result<T, GenerateError> {
    let mut bytes = Vec::new();
    for field in
        options.unknown_fields().iter().filter(|field| field.number == 1159)
    {
        match &field.data {
            UnknownFieldData::LengthDelimited(data) => {
                bytes.extend_from_slice(data)
            }
            _ => {
                return Err(GenerateError::new(
                    "Protovalidate option has an invalid wire type",
                ));
            }
        }
    }
    T::decode_from_slice(&bytes).map_err(|error| {
        GenerateError::new(format!(
            "cannot decode Protovalidate option: {error}"
        ))
    })
}

fn unknown(
    value: &impl ExtensionSet,
    path: &str,
    output: &mut Vec<(String, String)>,
) {
    for field in value.unknown_fields() {
        let mut bytes = Vec::new();
        field.write_to(&mut bytes);
        output.push((
            format!("{path}.unknown_field_{}", field.number),
            base64::engine::general_purpose::STANDARD.encode(bytes),
        ));
    }
}

pub(crate) fn field_rules(
    options: &impl ExtensionSet,
) -> Result<Rules<FieldRules>, GenerateError> {
    let value: FieldRules = decode(options)?;
    let mut unknowns = Vec::new();
    field_unknown(&value, "field", &mut unknowns);
    Ok(Rules { value, unknown: unknowns })
}

pub(crate) fn message_rules(
    options: &impl ExtensionSet,
) -> Result<Rules<MessageRules>, GenerateError> {
    let value: MessageRules = decode(options)?;
    let mut unknowns = Vec::new();
    unknown(&value, "message", &mut unknowns);
    for group in &value.oneof {
        unknown(group, "message.oneof", &mut unknowns);
    }
    Ok(Rules { value, unknown: unknowns })
}

pub(crate) fn oneof_rules(
    options: &impl ExtensionSet,
) -> Result<Rules<OneofRules>, GenerateError> {
    let value: OneofRules = decode(options)?;
    let mut unknowns = Vec::new();
    unknown(&value, "oneof", &mut unknowns);
    Ok(Rules { value, unknown: unknowns })
}

fn field_unknown(
    value: &FieldRules,
    path: &str,
    output: &mut Vec<(String, String)>,
) {
    use generated::field_rules::Type;
    if value.ignore == Some(Ignore::Always) {
        return;
    }
    unknown(value, path, output);
    macro_rules! leaves {
        ($value:expr, $($variant:ident),*) => {
            match $value {
                $(Some(Type::$variant(rule)) => unknown(&**rule, path, output),)*
                Some(Type::Repeated(rule)) => {
                    unknown(&**rule, path, output);
                    if let Some(items) = rule.items.as_option() { field_unknown(items, &format!("{path}.items"), output); }
                }
                Some(Type::Map(rule)) => {
                    unknown(&**rule, path, output);
                    if let Some(keys) = rule.keys.as_option() { field_unknown(keys, &format!("{path}.keys"), output); }
                    if let Some(values) = rule.values.as_option() { field_unknown(values, &format!("{path}.values"), output); }
                }
                None => {}
            }
        }
    }
    leaves!(
        &value.r#type,
        Float,
        Double,
        Int32,
        Int64,
        Uint32,
        Uint64,
        Sint32,
        Sint64,
        Fixed32,
        Fixed64,
        Sfixed32,
        Sfixed64,
        Bool,
        String,
        Bytes,
        Enum,
        Any,
        Duration,
        Timestamp,
        FieldMask
    );
}
