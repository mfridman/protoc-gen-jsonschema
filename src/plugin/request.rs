use std::collections::{BTreeMap, BTreeSet};

use super::RunError;
use super::compiler::CodeGeneratorRequest;
use super::descriptor::FileDescriptorProto;

/// A request with validated file names and generation targets.
///
/// This wrapper does not validate message declarations or link type references.
/// The file accessors prefer source descriptors, which include source retention options.
#[derive(Debug)]
pub struct Request {
    raw: CodeGeneratorRequest,
    files: BTreeMap<String, FileIndex>,
}

#[derive(Debug, Clone, Copy)]
enum FileIndex {
    Runtime(usize),
    Source(usize),
}

impl Request {
    /// Validate the request envelope and retain the complete message.
    pub fn new(raw: CodeGeneratorRequest) -> Result<Self, RunError> {
        let mut files = BTreeMap::new();
        for (index, file) in raw.proto_file.iter().enumerate() {
            let name = file_name(file)?;
            if files
                .insert(name.to_owned(), FileIndex::Runtime(index))
                .is_some()
            {
                return Err(invalid(format!(
                    "duplicate file descriptor: {name}"
                )));
            }
        }
        let mut targets = BTreeSet::new();
        for name in &raw.file_to_generate {
            if !files.contains_key(name) {
                return Err(invalid(format!(
                    "missing descriptor for generation target: {name}"
                )));
            }
            if !targets.insert(name.as_str()) {
                return Err(invalid(format!(
                    "duplicate generation target: {name}"
                )));
            }
        }
        let mut sources = BTreeSet::new();
        for (index, file) in raw.source_file_descriptors.iter().enumerate() {
            let name = file_name(file)?;
            if !targets.contains(name) {
                return Err(invalid(format!(
                    "source descriptor is not a generation target: {name}"
                )));
            }
            if !sources.insert(name) {
                return Err(invalid(format!(
                    "duplicate source descriptor: {name}"
                )));
            }
            files.insert(name.to_owned(), FileIndex::Source(index));
        }
        Ok(Self { raw, files })
    }

    /// Get the complete request, including unknown fields and original descriptor lists.
    pub fn raw(&self) -> &CodeGeneratorRequest {
        &self.raw
    }

    /// Return the original message without changing its descriptor lists.
    pub fn into_raw(self) -> CodeGeneratorRequest {
        self.raw
    }

    /// Get the parameter string without interpreting its contents.
    pub fn parameter(&self) -> Option<&str> {
        self.raw.parameter.as_deref()
    }

    /// Find a file by its import path.
    pub fn file(&self, name: &str) -> Option<&FileDescriptorProto> {
        self.files.get(name).map(|index| self.at(*index))
    }

    /// Get all files in file name order.
    pub fn files(&self) -> impl Iterator<Item = &FileDescriptorProto> {
        self.files.values().map(|index| self.at(*index))
    }

    /// Get the generation targets in request order.
    pub fn files_to_generate(
        &self,
    ) -> impl Iterator<Item = &FileDescriptorProto> {
        self.raw.file_to_generate.iter().map(|name| self.at(self.files[name]))
    }

    fn at(&self, index: FileIndex) -> &FileDescriptorProto {
        match index {
            FileIndex::Runtime(index) => &self.raw.proto_file[index],
            FileIndex::Source(index) => {
                &self.raw.source_file_descriptors[index]
            }
        }
    }
}

fn file_name(file: &FileDescriptorProto) -> Result<&str, RunError> {
    file.name
        .as_deref()
        .filter(|name| !name.is_empty())
        .ok_or_else(|| invalid("file descriptor has no name".into()))
}

fn invalid(message: String) -> RunError {
    RunError::InvalidRequest(message)
}
