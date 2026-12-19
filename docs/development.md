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

Install Rust, Go, protoc, Buf, and Python 3.
Use versions of Buf and protoc that support Edition 2026 and `google/protobuf/json_options.proto`.
Run the full suite from the repository root.

```sh
bash scripts/check.sh
```

The script checks formatting, lint results, documentation, tests, and packaging.
It compares output from protoc and Buf.
The conformance tests compare generated schemas with the Go implementations of ProtoJSON and Protovalidate.

### Upstream conformance

The full suite also runs the [Protovalidate v1.3.0 cases](https://github.com/bufbuild/protovalidate/tree/v1.3.0/tools/protovalidate-conformance/internal/cases).
The first run needs network access to download the pinned Go module and its dependencies.
The exporter runs in a temporary copy because the upstream harness keeps its cases in an internal Go package.

To run this comparison separately, use these commands.

```sh
python3 scripts/export-upstream.py
cargo test --locked --lib schema::upstream -- --ignored --nocapture
```

The test generates one schema per root message so an unsupported rule cannot exclude unrelated messages in the same file.
It checks each schema against the Draft 2020-12 meta-schema.
It then compares the validation result for the emitted ProtoJSON with the expected upstream verdict.

See `target/upstream/report.json` for each case and the totals.
The report lists proto2 targets, unmapped rules, expected compilation or runtime errors, and inputs without a ProtoJSON representation as separate skips.
The test fails on mismatches, unexpected generation errors, or fewer than 1,289 comparisons across the 2,886 pinned cases.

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
