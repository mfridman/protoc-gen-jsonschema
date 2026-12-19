use std::collections::BTreeSet;

use super::RunError;
use super::compiler::{CodeGeneratorResponse, code_generator_response::File};
use super::descriptor::Edition;

/// A response builder that retains access to the complete protocol message.
#[derive(Debug, Default)]
pub struct Response {
    raw: CodeGeneratorResponse,
}

impl From<CodeGeneratorResponse> for Response {
    fn from(raw: CodeGeneratorResponse) -> Self {
        Self { raw }
    }
}

impl Response {
    /// Get the complete response, including unknown fields.
    pub fn raw(&self) -> &CodeGeneratorResponse {
        &self.raw
    }

    /// Access protocol fields without adding wrapper methods.
    ///
    /// The runner validates the response after the handler returns.
    pub fn raw_mut(&mut self) -> &mut CodeGeneratorResponse {
        &mut self.raw
    }

    /// Return the complete response without changing its fields.
    pub fn into_raw(self) -> CodeGeneratorResponse {
        self.raw
    }

    /// Declare that the generator supports proto3 optional fields.
    pub fn support_proto3_optional(&mut self) {
        *self.raw.supported_features.get_or_insert(0) |= 1;
    }

    /// Declare the supported Protobuf Edition range.
    pub fn support_editions(&mut self, minimum: Edition, maximum: Edition) {
        self.support_edition_numbers(minimum as i32, maximum as i32);
    }

    pub(crate) fn support_edition_numbers(
        &mut self,
        minimum: i32,
        maximum: i32,
    ) {
        *self.raw.supported_features.get_or_insert(0) |= 2;
        self.raw.minimum_edition = Some(minimum);
        self.raw.maximum_edition = Some(maximum);
    }

    /// Add a complete output file. The runner checks its path and uniqueness.
    pub fn add_file(
        &mut self,
        name: impl Into<String>,
        content: impl Into<String>,
    ) {
        self.raw.file.push(File {
            name: Some(name.into()),
            content: Some(content.into()),
            ..Default::default()
        });
    }

    /// Check output paths, duplicate files, continuations, and capability declarations.
    ///
    /// Insertion entries can share a file name. Their order remains unchanged.
    pub fn validate(&self) -> Result<(), RunError> {
        let mut names = BTreeSet::new();
        let mut has_previous = false;
        for file in &self.raw.file {
            let name = file.name.as_deref().filter(|name| !name.is_empty());
            let insertion = file
                .insertion_point
                .as_deref()
                .filter(|point| !point.is_empty());
            match name {
                Some(name) => {
                    validate_path(name)?;
                    if insertion.is_none() && !names.insert(name) {
                        return Err(invalid(format!(
                            "duplicate output file: {name}"
                        )));
                    }
                    has_previous = true;
                }
                None if insertion.is_some() => {
                    return Err(invalid(
                        "insertion entry has no file name".into(),
                    ));
                }
                None if !has_previous => {
                    return Err(invalid(
                        "file continuation has no preceding file".into(),
                    ));
                }
                None => {}
            }
        }
        if self.raw.supported_features.unwrap_or(0) & 2 != 0 {
            match (self.raw.minimum_edition, self.raw.maximum_edition) {
                (Some(minimum), Some(maximum))
                    if minimum > 0 && minimum <= maximum => {}
                _ => {
                    return Err(invalid(
                        "Edition support requires a valid minimum and maximum"
                            .into(),
                    ));
                }
            }
        } else if self.raw.minimum_edition.is_some()
            || self.raw.maximum_edition.is_some()
        {
            return Err(invalid(
                "Edition bounds require the Edition support flag".into(),
            ));
        }
        Ok(())
    }
}

fn validate_path(name: &str) -> Result<(), RunError> {
    if name.contains(['\\', ':'])
        || name.chars().any(char::is_control)
        || name.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(invalid(format!(
            "output path must be a portable relative path: {name:?}"
        )));
    }
    Ok(())
}

fn invalid(message: String) -> RunError {
    RunError::InvalidResponse(message)
}
