fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let vendor = root.join("vendor/protovalidate");
    let output = root.join("src/validate/generated");
    std::fs::create_dir_all(&output).unwrap();
    buffa_build::Config::new()
        .files(&[vendor.join("buf/validate/validate.proto")])
        .includes(&[vendor])
        .out_dir(&output)
        .generate_views(false)
        .generate_json(true)
        .file_per_package(true)
        .compile()
        .unwrap();
    let path = output.join("buf.validate.rs");
    let generated = std::fs::read_to_string(&path).unwrap();
    let license = "// Copyright 2023-2026 Buf Technologies, Inc.\n// Licensed under the Apache License, Version 2.0.\n// See vendor/protovalidate/LICENSE.\n\n";
    std::fs::write(path, format!("{license}{generated}")).unwrap();
}
