# Generate JSON Schema

The plugin supports proto3 and Protobuf Editions 2023 and 2024.
It rejects proto2 generation targets but accepts proto2 option definitions as dependencies.

Install the plugin with the command in the [README](../README.md).
Make sure your `PATH` includes the Cargo binary directory, usually `$HOME/.cargo/bin`.
Run `protoc-gen-jsonschema --version` to check the installation.

## Buf

Save this configuration in `buf.gen.yaml` next to [`user.proto`](../README.md).

```yaml
version: v2
plugins:
  - local: protoc-gen-jsonschema
    out: gen/jsonschema
```

Run `buf generate user.proto` to write `gen/jsonschema/example.v1.User.schema.json`.

If your files import Protovalidate, add `buf.build/bufbuild/protovalidate` to the dependencies in `buf.yaml`.
Run `buf dep update` before generation.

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

## Protovalidate with protoc

The plugin translates [supported Protovalidate rules](protovalidate.md) automatically.
To try the example with the vendored Protovalidate schema, save this file as `example.proto` in the repository root.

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

```sh
mkdir -p gen/jsonschema
protoc -I . -I vendor/protovalidate \
  --jsonschema_out=gen/jsonschema example.proto
```

The schema requires all three fields. It accepts `enabled: false` and rejects an empty name or an age below 18.

By default, generation fails for unmapped rules, including custom CEL and predefined extensions.
To keep those rules as metadata, add `--jsonschema_opt=unsupported=annotate` to the command.
With Buf, add `opt: unsupported=annotate` to the plugin entry in `buf.gen.yaml`.

JSON Schema validators do not enforce the rules in `x-protovalidate-unmapped`.
Use Protovalidate at runtime to enforce them.
