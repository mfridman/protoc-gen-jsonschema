# Generate JSON Schema

The plugin supports proto3 and Protobuf Editions 2023, 2024, and 2026.
It rejects proto2 generation targets but accepts proto2 option definitions as dependencies.

Install the plugin with the command in the [README](../README.md).
Make sure your `PATH` includes the Cargo binary directory, usually `$HOME/.cargo/bin`.
Run `protoc-gen-jsonschema --version` to check the installation.

## Output

The plugin writes one file per message in the selected files, including nested messages.
Each file name consists of the fully qualified message name and the suffix `.schema.json`.
Each schema uses `$ref` to select the root message and bundles all necessary definitions under `$defs`.
The plugin includes imported messages only when a root message needs them.

The schemas describe standard ProtoJSON output. Parsers can accept additional input forms.

- Fields use their JSON names, including custom `json_name` values.
- 64-bit integers use decimal strings with exact range constraints.
- Bytes use padded base64. Enums use names or unknown numeric values.
- Messages preserve field presence and `oneof` constraints.
- Serializers can omit default values for fields that do not track presence.
- Well-known types use their ProtoJSON representations.

For `Any`, the schema checks the outer object and type URL constraints only.
For timestamps, enable format assertions in your validator to enforce `format: date-time`.

## Custom enum strings in Edition 2026

Use `(pb.enumvalue.json).string` to specify the JSON string for an enum value.
Save this example as `user.proto` and run `buf generate user.proto` with the [README configuration](../README.md).

```proto
edition = "2026";

package example.v1;

import option "google/protobuf/json_options.proto";

enum Status {
  STATUS_UNSPECIFIED = 0;
  STATUS_ACTIVE = 1 [(pb.enumvalue.json).string = "active"];
}

message User {
  Status status = 1;
}
```

The schema accepts `{"status":"active"}` and rejects `{"status":"STATUS_ACTIVE"}`.
Values without a custom string keep their Protobuf names.
The plugin also uses custom strings in Protovalidate constraints and examples.

## Protovalidate with Buf

The plugin translates [supported Protovalidate rules](protovalidate.md) automatically.
Start with the [README example](../README.md). Keep `buf.gen.yaml` and replace the contents of `user.proto` with this definition.

```proto
syntax = "proto3";

package example.v1;

import "buf/validate/validate.proto";

message User {
  string name = 1 [(buf.validate.field).string.min_len = 1];
  int32 age = 2 [(buf.validate.field).int32.gte = 18];
  optional bool enabled = 3 [(buf.validate.field).required = true];
}
```

Add Protovalidate as a dependency in `buf.yaml`.

```yaml
version: v2
deps:
  - buf.build/bufbuild/protovalidate
```

```sh
buf dep update
buf generate user.proto
```

The schema requires all three fields. It accepts `enabled: false` and rejects an empty name or an age below 18.

By default, generation fails for unmapped rules, including custom CEL and predefined extensions.
To keep those rules as metadata, add `opt: unsupported=annotate` to the plugin entry in `buf.gen.yaml`.

JSON Schema validators do not enforce the rules in `x-protovalidate-unmapped`.
Use Protovalidate at runtime to enforce them.

## Generate with protoc

For the [README example](../README.md), run this command next to `user.proto`.

```sh
mkdir -p gen/jsonschema
protoc --jsonschema_out=gen/jsonschema user.proto
```

For the [Protovalidate example](#protovalidate-with-buf), include the directory that contains `buf/validate/validate.proto`.
This command uses the vendored copy from the repository root.

```sh
mkdir -p gen/jsonschema
protoc -I . -I vendor/protovalidate \
  --jsonschema_out=gen/jsonschema user.proto
```

To keep unmapped rules as metadata, add `--jsonschema_opt=unsupported=annotate` to the command.
