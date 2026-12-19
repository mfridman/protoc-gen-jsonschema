# Protovalidate schema

Source: https://github.com/bufbuild/protovalidate/tree/v1.3.0

The schema and license come from Protovalidate v1.3.0.
The plugin uses generated Buffa types to decode these options.

Regenerate the Rust types with:

```sh
cargo run --manifest-path tools/generate-rules/Cargo.toml
```

Generation requires protoc and Buffa 0.9.2.
Normal plugin builds use the checked-in Rust types.
