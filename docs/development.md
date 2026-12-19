# Development

## Build from source

Run these commands from the repository root.

```sh
cargo install --path . --locked
protoc-gen-jsonschema --version
```

Normal builds use the checked-in Rust types and do not require `protoc`.
See the [Protovalidate schema notes](../vendor/protovalidate/README.md) to regenerate the bindings.

The [plugin module](plugin.md) handles protocol I/O and validates requests and responses.
Both the schema generator and the [descriptor inventory example](../examples/descriptor_inventory.rs) use this module.
The schema generator indexes descriptors and translates Protobuf types and validation rules into JSON Schema.

## Checks

Install Rust, Go, protoc, Buf, and Python 3. Then run the full suite.

```sh
bash scripts/check.sh
```

The script checks formatting, lint results, documentation, tests, and packaging.
It compares output from protoc and Buf.
The conformance tests compare generated schemas with the Go implementations of ProtoJSON and Protovalidate.

## Release checks

- Validate generated schemas with a Draft 2020-12 validator.
- Check scalar boundaries, field presence, maps, enums, recursive messages, and well-known types.
- Check `oneof` mutual exclusion and synthetic optional groups.
- Check imported types, custom JSON names, and source comments.
- Check malformed requests, invalid parameters, and unsupported inputs.
- Verify deterministic output across repeated runs and changes in descriptor order.
- Document supported behavior, known limits, and installation commands.

## License

Original code uses the [MIT license](../LICENSE).
The vendored schema and generated bindings retain Apache-2.0. See the [third-party notices](../THIRD_PARTY.md).
