use buffa::Message;
use protoc_gen_jsonschema::plugin::{
    compiler::CodeGeneratorRequest, descriptor::FileDescriptorSet,
};
use std::{path::Path, process::Command};

pub fn compile(directory: &str, file: &str) -> CodeGeneratorRequest {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let temporary = tempfile::tempdir().unwrap();
    let descriptors = temporary.path().join("descriptors.bin");
    let output = Command::new("protoc")
        .arg(format!(
            "--proto_path={}",
            root.join("tests/fixtures").join(directory).display()
        ))
        .arg(format!(
            "--proto_path={}",
            root.join("vendor/protovalidate").display()
        ))
        .arg(format!("--descriptor_set_out={}", descriptors.display()))
        .args(["--include_imports", "--include_source_info", file])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let set = FileDescriptorSet::decode_from_slice(
        &std::fs::read(descriptors).unwrap(),
    )
    .unwrap();
    CodeGeneratorRequest {
        file_to_generate: vec![file.into()],
        proto_file: set.file,
        ..Default::default()
    }
}
