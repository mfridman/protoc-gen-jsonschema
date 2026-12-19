# Third-party code

Original code in this repository uses the [MIT license](LICENSE).
The following files retain their upstream license:

| Files | Source | License |
| --- | --- | --- |
| `vendor/protovalidate/buf/validate/validate.proto` | Protovalidate v1.3.0 | Apache-2.0 |
| `src/validate/generated/buf.validate.rs` | Generated from that schema with Buffa 0.9.2 | Apache-2.0 |

Copyright 2023-2026 Buf Technologies, Inc.
The [Apache-2.0 license](vendor/protovalidate/LICENSE) accompanies these files.

The Cargo package includes both sets of files, so its license expression is `MIT AND Apache-2.0`.
This expression records the licenses of separate parts. It does not offer a choice between them.
