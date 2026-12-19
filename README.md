# protoc-gen-jsonschema

Use [Buf](https://buf.build/) to generate JSON Schema Draft 2020-12 from Protobuf messages.
Each schema describes the ProtoJSON output of one message.

Install the plugin.

```sh
cargo install --locked --git https://github.com/mfridman/protoc-gen-jsonschema \
  protoc-gen-jsonschema
```

Save this message in `user.proto`.

```proto
syntax = "proto3";

package example.v1;

message User {
  string display_name = 1;
}
```

Save this configuration in `buf.gen.yaml` next to `user.proto`.

```yaml
version: v2
plugins:
  - local: protoc-gen-jsonschema
    out: gen/jsonschema
```

```sh
buf generate user.proto
```

Buf writes `gen/jsonschema/example.v1.User.schema.json` with the JSON field name `displayName`.

[Usage](docs/usage.md) | [Protovalidate rules](docs/protovalidate.md) | [Development](docs/development.md)
