#!/usr/bin/env python3
"""Compare the compiled JSON Schema plugin through protoc and Buf."""

import json
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent.parent
PLUGIN = ROOT / "target/debug/protoc-gen-jsonschema"


def run(args, **kwargs):
    result = subprocess.run(args, capture_output=True, timeout=30, **kwargs)
    if result.returncode != 0:
        raise RuntimeError(result.stderr.decode())
    return result


def main():
    with tempfile.TemporaryDirectory(prefix="protoc-jsonschema-") as temporary:
        root = Path(temporary)
        proto = root / "proto"
        proto.mkdir()
        shutil.copyfile(ROOT / "tests/fixtures/validate/core.proto", proto / "core.proto")
        for name in ("current.proto", "enum_json.proto"):
            shutil.copyfile(ROOT / "tests/fixtures/editions" / name, proto / name)
        shutil.copytree(ROOT / "vendor/protovalidate", root / "vendor")
        (root / "buf.yaml").write_text("version: v2\nmodules:\n  - path: proto\n  - path: vendor\n")
        protoc_output = root / "protoc-output"
        protoc_output.mkdir()
        run([
            "protoc", f"--proto_path={proto}", f"--proto_path={root / 'vendor'}",
            f"--plugin=protoc-gen-jsonschema={PLUGIN}", f"--jsonschema_out={protoc_output}",
            "core.proto", "current.proto", "enum_json.proto",
        ])
        template = json.dumps({"version": "v2", "plugins": [{
            "local": str(PLUGIN), "out": str(root / "buf-output"), "strategy": "all",
        }]})
        run(["buf", "generate", "proto", "--template", template], cwd=root)
        expected = {file.name: file.read_bytes() for file in protoc_output.glob("*.json")}
        actual = {file.name: file.read_bytes() for file in (root / "buf-output").glob("*.json")}
        assert expected and actual == expected
        assert b'"minLength"' in actual["fixture.validate.v1.User.schema.json"]
        user = json.loads(actual["fixture.json.v1.User.schema.json"])
        status = user["$defs"]["fixture.json.v1.User"]["properties"]["status"]
        assert status["anyOf"][0]["enum"] == ["unspecified", "active", "", "STATUS_OTHER"]
        print(f"protoc and Buf produced {len(actual)} identical schemas.")


if __name__ == "__main__":
    main()
