use std::io::{self, Read, Write};

use buffa::{ExtensionSet, Message};
use protoc_gen_jsonschema::plugin::{
    self, GenerateError, Request, Response, RunError,
    compiler::{
        CodeGeneratorRequest, CodeGeneratorResponse,
        code_generator_response::File,
    },
    descriptor::{Edition, FileDescriptorProto, FileOptions},
};

fn file(name: &str) -> FileDescriptorProto {
    FileDescriptorProto { name: Some(name.into()), ..Default::default() }
}

fn request() -> CodeGeneratorRequest {
    CodeGeneratorRequest {
        file_to_generate: vec!["main.proto".into()],
        proto_file: vec![file("dependency.proto"), file("main.proto")],
        ..Default::default()
    }
}

#[test]
fn streams_a_request_and_complete_response() {
    let mut raw = request();
    raw.parameter = Some("a=b=c,flag".into());
    let mut output = Vec::new();
    plugin::run(raw.encode_to_vec().as_slice(), &mut output, |request| {
        assert_eq!(request.parameter(), Some("a=b=c,flag"));
        assert_eq!(request.files().count(), 2);
        assert_eq!(request.files_to_generate().count(), 1);
        let mut response = Response::default();
        response.support_proto3_optional();
        response.support_editions(Edition::Edition2023, Edition::Edition2024);
        response.add_file("nested/result.txt", "generated\n");
        Ok(response)
    })
    .unwrap();
    let response = CodeGeneratorResponse::decode_from_slice(&output).unwrap();
    assert!(response.error.is_none());
    assert_eq!(response.supported_features, Some(3));
    assert_eq!(response.minimum_edition, Some(1000));
    assert_eq!(response.maximum_edition, Some(1001));
    assert_eq!(response.file[0].name.as_deref(), Some("nested/result.txt"));
    assert_eq!(response.file[0].content.as_deref(), Some("generated\n"));
}

#[test]
fn generation_errors_use_the_response_error_field() {
    for message in ["unsupported field", ""] {
        let mut output = Vec::new();
        plugin::run(request().encode_to_vec().as_slice(), &mut output, |_| {
            Err(GenerateError::new(message))
        })
        .unwrap();
        let response =
            CodeGeneratorResponse::decode_from_slice(&output).unwrap();
        assert!(response.error.is_some_and(|error| !error.is_empty()));
        assert!(response.file.is_empty());
    }
}

#[test]
fn malformed_wire_and_envelope_fail_before_generation() {
    let mut output = Vec::new();
    let error =
        plugin::run([0xff].as_slice(), &mut output, |_| panic!("handler ran"))
            .unwrap_err();
    assert!(matches!(error, RunError::Decode(_)));
    assert!(output.is_empty());

    let mut raw = request();
    raw.file_to_generate.push("missing.proto".into());
    let error =
        plugin::run(raw.encode_to_vec().as_slice(), &mut output, |_| {
            panic!("handler ran")
        })
        .unwrap_err();
    assert!(matches!(error, RunError::InvalidRequest(_)));
    assert!(output.is_empty());
}

#[test]
fn rejects_ambiguous_request_envelopes() {
    let changes: [fn(&mut CodeGeneratorRequest); 5] = [
        |raw| raw.proto_file.push(file("main.proto")),
        |raw| raw.proto_file.push(FileDescriptorProto::default()),
        |raw| raw.file_to_generate.push("main.proto".into()),
        |raw| raw.source_file_descriptors.push(file("dependency.proto")),
        |raw| {
            raw.source_file_descriptors =
                vec![file("main.proto"), file("main.proto")]
        },
    ];
    for change in changes {
        let mut raw = request();
        change(&mut raw);
        assert!(matches!(Request::new(raw), Err(RunError::InvalidRequest(_))));
    }
}

#[test]
fn source_options_and_unknown_protocol_fields_remain_accessible() {
    let mut raw = request();
    let mut source = file("main.proto");
    let options =
        FileOptions::decode_from_slice(&[0x80, 0xb5, 0x18, 0x07]).unwrap();
    assert_eq!(options.unknown_fields().iter().count(), 1);
    source.options = options.into();
    raw.source_file_descriptors.push(source);
    let unknown =
        buffa::UnknownFields::decode_from_slice(&[0xa0, 0x06, 0x01]).unwrap();
    *raw.unknown_fields_mut() = unknown;

    let bytes = raw.encode_to_vec();
    let decoded = CodeGeneratorRequest::decode_from_slice(&bytes).unwrap();
    let request = Request::new(decoded).unwrap();
    assert!(request.raw().proto_file[1].options.unknown_fields().is_empty());
    assert_eq!(
        request
            .file("main.proto")
            .unwrap()
            .options
            .unknown_fields()
            .iter()
            .count(),
        1
    );
    assert_eq!(
        request
            .files_to_generate()
            .next()
            .unwrap()
            .options
            .unknown_fields()
            .iter()
            .count(),
        1
    );
    assert_eq!(request.into_raw().encode_to_vec(), bytes);
}

#[test]
fn preserves_raw_response_fields_insertion_order_and_continuations() {
    let mut response = Response::default();
    response.add_file("a.txt", "start");
    response
        .raw_mut()
        .file
        .push(File { content: Some("end".into()), ..Default::default() });
    for content in ["first", "second"] {
        response.raw_mut().file.push(File {
            name: Some("a.txt".into()),
            insertion_point: Some("point".into()),
            content: Some(content.into()),
            ..Default::default()
        });
    }
    response.raw_mut().supported_features = Some(1 << 12);
    *response.raw_mut().unknown_fields_mut() =
        buffa::UnknownFields::decode_from_slice(&[0xa0, 0x06, 0x01]).unwrap();
    let expected = response.raw().encode_to_vec();
    let mut output = Vec::new();
    plugin::run(request().encode_to_vec().as_slice(), &mut output, |_| {
        Ok(response)
    })
    .unwrap();
    assert_eq!(output, expected);
}

#[test]
fn rejects_invalid_output_before_writing() {
    for name in [
        "", "../a", "/a", "a/../b", "a/./b", "a//b", "a/", "a\\b", "C:a",
        "a\0b",
    ] {
        let mut output = Vec::new();
        let error = plugin::run(
            request().encode_to_vec().as_slice(),
            &mut output,
            |_| {
                let mut response = Response::default();
                response.add_file(name, "content");
                Ok(response)
            },
        )
        .unwrap_err();
        assert!(matches!(error, RunError::InvalidResponse(_)), "{name:?}");
        assert!(output.is_empty());
    }
    let mut response = Response::default();
    response.add_file("same", "one");
    response.add_file("same", "two");
    assert!(response.validate().is_err());
    let response = Response::from(CodeGeneratorResponse {
        file: vec![File {
            content: Some("orphan".into()),
            ..Default::default()
        }],
        ..Default::default()
    });
    assert!(response.validate().is_err());
}

#[test]
fn rejects_incomplete_or_reversed_edition_capabilities() {
    for (flags, min, max) in [
        (2, None, None),
        (2, Some(1001), Some(1000)),
        (0, Some(1000), Some(1001)),
    ] {
        let response = Response::from(CodeGeneratorResponse {
            supported_features: Some(flags),
            minimum_edition: min,
            maximum_edition: max,
            ..Default::default()
        });
        assert!(response.validate().is_err());
    }
}

struct FailedRead;
impl Read for FailedRead {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("read failure"))
    }
}

struct FailedWrite;
impl Write for FailedWrite {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("write failure"))
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn io_failures_return_to_the_caller() {
    let mut output = Vec::new();
    assert!(matches!(
        plugin::run(FailedRead, &mut output, |_| panic!("handler ran")),
        Err(RunError::Io(_))
    ));
    assert!(output.is_empty());
    let result =
        plugin::run(request().encode_to_vec().as_slice(), FailedWrite, |_| {
            let mut response = Response::default();
            response.add_file("result", "content");
            Ok(response)
        });
    assert!(matches!(result, Err(RunError::Io(_))));
}
