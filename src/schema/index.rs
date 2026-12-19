use std::collections::BTreeMap;

use buffa_descriptor::features::{self, ResolvedFeatures};

use crate::plugin::descriptor::{
    DescriptorProto, Edition, EnumDescriptorProto, FileDescriptorProto,
};
use crate::plugin::{GenerateError, Request};

pub struct MessageInfo<'a> {
    pub descriptor: &'a DescriptorProto,
    pub file: &'a FileDescriptorProto,
    pub features: ResolvedFeatures,
    pub path: Vec<i32>,
}

pub struct EnumInfo<'a> {
    pub descriptor: &'a EnumDescriptorProto,
    pub features: ResolvedFeatures,
}

pub struct Index<'a> {
    pub messages: BTreeMap<String, MessageInfo<'a>>,
    pub enums: BTreeMap<String, EnumInfo<'a>>,
}

impl<'a> Index<'a> {
    pub fn new(request: &'a Request) -> Result<Self, GenerateError> {
        let mut index =
            Self { messages: BTreeMap::new(), enums: BTreeMap::new() };
        for file in request.files() {
            let prefix = file.package.as_deref().unwrap_or_default();
            let features = features::for_file(file);
            for (i, message) in file.message_type.iter().enumerate() {
                index.message(
                    file,
                    prefix,
                    message,
                    features,
                    vec![4, i as i32],
                )?;
            }
            for value in &file.enum_type {
                index.enumeration(prefix, value, features)?;
            }
        }
        Ok(index)
    }

    fn message(
        &mut self,
        file: &'a FileDescriptorProto,
        parent: &str,
        message: &'a DescriptorProto,
        parent_features: ResolvedFeatures,
        path: Vec<i32>,
    ) -> Result<(), GenerateError> {
        if path.len() > 200 {
            return Err(GenerateError::new(
                "message nesting exceeds 100 levels",
            ));
        }
        let name = qualify(parent, message.name.as_deref())?;
        self.unique(&name)?;
        let features = features::resolve_child(
            &parent_features,
            features::message_features(message),
        );
        self.messages.insert(
            name.clone(),
            MessageInfo {
                descriptor: message,
                file,
                features,
                path: path.clone(),
            },
        );
        for (i, nested) in message.nested_type.iter().enumerate() {
            let mut child = path.clone();
            child.extend([3, i as i32]);
            self.message(file, &name, nested, features, child)?;
        }
        for value in &message.enum_type {
            self.enumeration(&name, value, features)?;
        }
        Ok(())
    }

    fn enumeration(
        &mut self,
        parent: &str,
        descriptor: &'a EnumDescriptorProto,
        parent_features: ResolvedFeatures,
    ) -> Result<(), GenerateError> {
        let name = qualify(parent, descriptor.name.as_deref())?;
        self.unique(&name)?;
        let features = features::resolve_child(
            &parent_features,
            features::enum_features(descriptor),
        );
        self.enums.insert(name, EnumInfo { descriptor, features });
        Ok(())
    }

    fn unique(&self, name: &str) -> Result<(), GenerateError> {
        if self.messages.contains_key(name) || self.enums.contains_key(name) {
            return Err(GenerateError::new(format!(
                "duplicate Protobuf symbol: {name}"
            )));
        }
        Ok(())
    }
}

pub fn qualify(
    parent: &str,
    name: Option<&str>,
) -> Result<String, GenerateError> {
    let name = name
        .filter(|name| !name.is_empty())
        .ok_or_else(|| GenerateError::new("declaration has no name"))?;
    Ok(if parent.is_empty() { name.into() } else { format!("{parent}.{name}") })
}

pub fn check_syntax(file: &FileDescriptorProto) -> Result<(), GenerateError> {
    match (file.syntax.as_deref(), file.edition) {
        (Some("proto3"), _) => Ok(()),
        (
            Some("editions"),
            Some(Edition::Edition2023 | Edition::Edition2024),
        ) => Ok(()),
        _ => Err(GenerateError::new(format!(
            "{}: only proto3 and Editions 2023/2024 are supported",
            file.name.as_deref().unwrap_or("<unnamed>")
        ))),
    }
}

pub fn description(file: &FileDescriptorProto, path: &[i32]) -> Option<String> {
    let location = file
        .source_code_info
        .location
        .iter()
        .find(|location| location.path == path)?;
    let text = [
        location.leading_comments.as_deref(),
        location.trailing_comments.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .filter(|text| !text.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n");
    (!text.is_empty()).then_some(text)
}
