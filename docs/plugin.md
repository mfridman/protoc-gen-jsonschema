# Plugin module

The experimental `plugin` module handles the protoc plugin protocol.
The JSON Schema generator and the [descriptor inventory example](../examples/descriptor_inventory.rs) both use it.

The module uses Buffa 0.9.2 for protocol messages and binary encoding.
It uses `std`, `buffa`, `buffa-descriptor`, and `thiserror`.
It does not enable runtime reflection.

## API

```rust
use protoc_gen_jsonschema::plugin::{self, GenerateError, Request, Response};

fn generate(request: &Request) -> Result<Response, GenerateError> {
    let mut response = Response::default();
    response.support_proto3_optional();
    for file in request.files_to_generate() {
        let name = file.name.as_deref().unwrap();
        response.add_file(format!("{name}.txt"), "generated\n");
    }
    Ok(response)
}

fn main() -> Result<(), plugin::RunError> {
    plugin::run(std::io::stdin().lock(), std::io::stdout().lock(), generate)
}
```

`run` takes a reader, a writer, and a handler.
Tests can supply byte slices and byte buffers.
The executable controls arguments, diagnostics, and process exit.

`Request::raw()` provides the complete `CodeGeneratorRequest`.
`Response::raw_mut()` provides the complete `CodeGeneratorResponse`.
The wrappers retain unknown fields, custom option bytes, compiler versions, and source descriptors.
They do not interpret custom options.

File accessors prefer `source_file_descriptors` when available.
Those descriptors retain source options that `proto_file` omits for generation targets.
The raw request keeps both descriptor lists unchanged.

## Validation and errors

Request validation rejects missing file names, duplicate descriptors, missing targets, and inconsistent source descriptor lists.
It does not link symbols or validate message definitions.
Each generator owns that policy.

Response validation checks portable relative paths, duplicate complete files, file continuations, and Edition declarations.
Insertion entries can share output paths.
The module preserves response order and accepts unknown capability bits.

Handler errors use `CodeGeneratorResponse.error` and return successfully from `run`.
I/O errors, malformed wire data, and invalid envelopes return `RunError`.
Executables report these errors on stderr and exit with a failure status.
Validation completes before output starts. A later write failure can still leave partial output.

## Check the independent consumer

```sh
cargo build --example protoc-gen-inventory
python3 scripts/check-inventory.py
```

The check requires `protoc`, `buf`, and Python 3.
It covers imported files, nested declarations, optional fields, map entries, Editions, and process errors.
