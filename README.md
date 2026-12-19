# protoc-gen-jsonschema

Generate JSON Schema Draft 2020-12 from Protobuf messages with `protoc` or Buf.
Each schema describes the JSON that a ProtoJSON serializer emits.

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

Generate `example.v1.User.schema.json`.

```sh
protoc --jsonschema_out=. user.proto
```

The schema uses the JSON field name `displayName`.

[Usage and Buf setup](docs/usage.md) | [Protovalidate rules](docs/protovalidate.md) | [Development](docs/development.md)
