#!/usr/bin/env python3
"""Check the compiled inventory plugin with protoc and Buf."""

import json
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parent.parent
PLUGIN = ROOT / "target/debug/examples/protoc-gen-inventory"


def run(args, **kwargs):
    return subprocess.run(args, check=True, capture_output=True, timeout=30, **kwargs)


def main():
    with tempfile.TemporaryDirectory(prefix="protoc-inventory-") as temporary:
        root = Path(temporary)
        proto = root / "proto"
        proto.mkdir()
        (proto / "dependency.proto").write_text(
            'syntax = "proto3"; package sample; message Dependency {}\n'
        )
        (proto / "main.proto").write_text(
            'syntax = "proto3"; package sample; import "dependency.proto";\n'
            "message Main {\n"
            "  message Nested {}\n"
            "  enum State { UNKNOWN = 0; }\n"
            "  optional string name = 1;\n"
            "  map<string, Dependency> records = 2;\n"
            "}\n"
            "service Example { rpc Get(Main) returns (Dependency); }\n"
        )
        (proto / "edition.proto").write_text(
            'edition = "2024"; package sample; message EditionMessage {}\n'
        )
        expected = (
            "enum sample.Main.State\n"
            "file main.proto\n"
            "message sample.Main\n"
            "message sample.Main.Nested\n"
            "service sample.Example\n"
        )
        protoc_out = root / "protoc"
        protoc_out.mkdir()
        command = [
            "protoc", f"--proto_path={proto}",
            f"--plugin=protoc-gen-inventory={PLUGIN}",
            f"--inventory_out={protoc_out}", "main.proto",
        ]
        run(command)
        assert (protoc_out / "descriptor-inventory.txt").read_text() == expected
        run(command)
        assert (protoc_out / "descriptor-inventory.txt").read_text() == expected
        run(command[:-1] + ["edition.proto"])
        assert (protoc_out / "descriptor-inventory.txt").read_text() == (
            "file edition.proto\nmessage sample.EditionMessage\n"
        )

        buf_out = root / "buf-output"
        (proto / "buf.yaml").write_text("version: v2\n")
        template = json.dumps({
            "version": "v2",
            "plugins": [{"local": str(PLUGIN), "out": str(buf_out)}],
        })
        run(["buf", "generate", "--template", template, "--path", "main.proto"], cwd=proto)
        assert (buf_out / "descriptor-inventory.txt").read_text() == expected

        malformed = subprocess.run([str(PLUGIN)], input=b"\xff", capture_output=True, timeout=10)
        assert malformed.returncode != 0
        assert malformed.stdout == b""
        assert b"cannot decode plugin request" in malformed.stderr

        # Field 2 contains an unsupported parameter in an otherwise empty request.
        rejected = run([str(PLUGIN)], input=b"\x12\x01x")
        assert rejected.stderr == b""
        assert b"the inventory plugin has no parameters" in rejected.stdout

    print("Inventory checks passed: protoc, Buf, Editions, repeatability, and process errors.")


if __name__ == "__main__":
    main()
