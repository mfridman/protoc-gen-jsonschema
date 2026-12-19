//! Read Edition 2026 fields that Buffa 0.9.2 preserves as unknown fields.

use std::borrow::Cow;

use buffa::{ExtensionSet, UnknownFieldData, UnknownFields};
use buffa_descriptor::features::{self, ResolvedFeatures};

use crate::plugin::GenerateError;
use crate::plugin::descriptor::{
    Edition, EnumValueDescriptorProto, FileDescriptorProto,
};

pub(super) const EDITION_2026: i32 = 1002;

pub(super) fn check_syntax(
    file: &FileDescriptorProto,
) -> Result<(), GenerateError> {
    let supported = match file.syntax.as_deref() {
        Some("proto3") => true,
        Some("editions") => edition_number(file).is_some_and(|number| {
            (Edition::Edition2023 as i32..=EDITION_2026).contains(&number)
        }),
        _ => false,
    };
    if supported {
        return Ok(());
    }
    Err(GenerateError::new(format!(
        "{}: only proto3 and Editions 2023, 2024, and 2026 are supported",
        file.name.as_deref().unwrap_or("<unnamed>")
    )))
}

fn edition_number(file: &FileDescriptorProto) -> Option<i32> {
    // FileDescriptorProto.edition is a closed enum. Reject conflicting values.
    let mut unknown = file.unknown_fields().iter().filter(|f| f.number == 14);
    match (file.edition, unknown.next()) {
        (Some(edition), None) => Some(edition as i32),
        (None, Some(field)) if unknown.next().is_none() => {
            let UnknownFieldData::Varint(number) = field.data else {
                return None;
            };
            i32::try_from(number).ok()
        }
        _ => None,
    }
}

pub(super) fn file_features(file: &FileDescriptorProto) -> ResolvedFeatures {
    if file.syntax.as_deref() == Some("editions")
        && edition_number(file) == Some(EDITION_2026)
    {
        // Edition 2026 retains the 2023 defaults for presence and enum openness.
        return features::resolve_child(
            &ResolvedFeatures::edition_2023_defaults(),
            file.options.features.as_option(),
        );
    }
    features::for_file(file)
}

pub(super) fn enum_json_name(
    value: &EnumValueDescriptorProto,
) -> Result<Cow<'_, str>, GenerateError> {
    let name = value.name.as_deref().unwrap_or_default();
    let invalid = |reason: &str| {
        GenerateError::new(format!(
            "{name}: invalid (pb.enumvalue.json): {reason}"
        ))
    };
    // google/protobuf/json_enumvalue_options.proto defines extension 998.
    let mut custom = None;
    for option in
        value.options.unknown_fields().iter().filter(|f| f.number == 998)
    {
        let UnknownFieldData::LengthDelimited(data) = &option.data else {
            return Err(invalid("expected a message"));
        };
        // An empty options message specifies the default string, "".
        custom.get_or_insert_with(String::new);
        let fields = UnknownFields::decode_from_slice(data)
            .map_err(|error| invalid(&error.to_string()))?;
        for field in fields {
            if field.number != 1 {
                continue;
            }
            let UnknownFieldData::LengthDelimited(bytes) = field.data else {
                return Err(invalid("expected a string"));
            };
            custom = Some(
                String::from_utf8(bytes)
                    .map_err(|_| invalid("invalid UTF-8"))?,
            );
        }
    }
    Ok(match custom {
        Some(string) => Cow::Owned(string),
        None => Cow::Borrowed(name),
    })
}
