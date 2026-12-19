#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps
go -C tools/conformance build -o ../../target/protojson-oracle .
python3 scripts/export-upstream.py
cargo test --locked --all-targets -- --include-ignored
cargo build --locked --example protoc-gen-inventory
python3 scripts/check-inventory.py
python3 scripts/check-jsonschema.py
cargo package --locked --allow-dirty
