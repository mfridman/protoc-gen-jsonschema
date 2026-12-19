#!/usr/bin/env python3
"""Export the official Protovalidate v1.3.0 cases for the Rust tests."""

import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parent.parent
MODULE = "github.com/bufbuild/protovalidate/tools@v0.0.0-20261204192036-48b1d1ffb6b3"
CHECKSUM = "h1:A2aR8k6FnqCstTGNpLEnqIxJ+q0NKv0iS5wAAlUWB00="


def main():
    data = subprocess.check_output(
        ["go", "mod", "download", "-json", MODULE], timeout=120
    )
    module = json.loads(data)
    if module["Sum"] != CHECKSUM:
        raise ValueError("unexpected Protovalidate tools checksum")
    output = ROOT / "target/upstream"
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        # The upstream harness keeps its cases in an internal Go package.
        with zipfile.ZipFile(module["Zip"]) as archive:
            archive.extractall(tmp)
        tools = Path(tmp) / MODULE
        export = tools / "protovalidate-conformance/export"
        shutil.copytree(ROOT / "tools/upstream", export)
        subprocess.run(
            ["go", "run", "-mod=readonly", "./protovalidate-conformance/export", output],
            cwd=tools,
            check=True,
            timeout=180,
        )


if __name__ == "__main__":
    main()
