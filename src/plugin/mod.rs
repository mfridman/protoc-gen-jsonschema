//! Support for protoc plugins.
//!
//! This module uses the standard library, Buffa, and `thiserror`.
//! It does not resolve Protobuf symbols or apply generator policy.
//! Handlers can access the complete protocol messages through the wrappers.
//!
//! Generation errors become response errors. I/O, decoding, and protocol errors
//! return from [`run`] so the executable can report them on stderr and exit unsuccessfully.

mod request;
mod response;

use std::io::{Read, Write};

use buffa::Message;
pub use buffa_descriptor::generated::{compiler, descriptor};
use thiserror::Error;

pub use request::Request;
pub use response::Response;

/// An error that prevents generation for a valid plugin request.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct GenerateError(String);

impl GenerateError {
    /// Create an error with a message for the compiler user.
    pub fn new(message: impl Into<String>) -> Self {
        let message = message.into();
        Self(if message.is_empty() {
            "generation failed".into()
        } else {
            message
        })
    }
}

/// An I/O, decoding, or protocol error.
#[derive(Debug, Error)]
pub enum RunError {
    /// Reading the request or writing the response failed.
    #[error("plugin I/O failed: {0}")]
    Io(#[from] std::io::Error),
    /// The request contains invalid Protobuf wire data.
    #[error("cannot decode plugin request: {0}")]
    Decode(#[from] buffa::DecodeError),
    /// The request has inconsistent file names or generation targets.
    #[error("invalid plugin request: {0}")]
    InvalidRequest(String),
    /// The response has invalid output files or capability declarations.
    #[error("invalid plugin response: {0}")]
    InvalidResponse(String),
}

/// Process one request without reading or writing process globals.
pub fn run(
    mut input: impl Read,
    mut output: impl Write,
    generate: impl FnOnce(&Request) -> Result<Response, GenerateError>,
) -> Result<(), RunError> {
    let mut bytes = Vec::new();
    input.read_to_end(&mut bytes)?;
    let raw = compiler::CodeGeneratorRequest::decode_from_slice(&bytes)?;
    let request = Request::new(raw)?;
    let response = match generate(&request) {
        Ok(response) => response,
        Err(error) => Response::from(compiler::CodeGeneratorResponse {
            error: Some(error.to_string()),
            ..Default::default()
        }),
    };
    response.validate()?;
    output.write_all(&response.raw().encode_to_vec())?;
    output.flush()?;
    Ok(())
}
