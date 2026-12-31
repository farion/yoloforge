#!/usr/bin/env python3
"""Refresh pinned, offline Swagger UI assets; verify the complete npm archive."""

import base64
import hashlib
import io
import json
import tarfile
import urllib.request
from pathlib import Path

VERSION = "5.31.0"
INTEGRITY = (
    "zSUTIck02fSga6rc0RZP3b7J7wgHXwLea8ZjgLA3Vgnb8QeOl3Wou2/j5QkzSGeoz6HusP/coYuJl33aQxQZpg=="
)
HERE = Path(__file__).resolve().parent


def main():
    url = f"https://registry.npmjs.org/swagger-ui-dist/-/swagger-ui-dist-{VERSION}.tgz"
    with urllib.request.urlopen(url, timeout=60) as response:
        archive = response.read()
    if base64.b64encode(hashlib.sha512(archive).digest()).decode() != INTEGRITY:
        raise SystemExit("Swagger UI archive integrity mismatch")
    target = HERE / "vendor"
    target.mkdir(exist_ok=True)
    checksums = {}
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as package:
        for name in (
            "swagger-ui.css",
            "swagger-ui-bundle.js",
            "swagger-ui-standalone-preset.js",
            "favicon-32x32.png",
            "LICENSE",
            "NOTICE",
        ):
            member = package.extractfile("package/" + name)
            if member is None:
                raise SystemExit(f"Missing package asset: {name}")
            data = member.read()
            (target / name).write_bytes(data)
            checksums[name] = hashlib.sha256(data).hexdigest()
    (target / "checksums.json").write_text(json.dumps(checksums, indent=2) + "\n")
    print(f"Swagger UI {VERSION}: downloaded and SHA-512 verified")


if __name__ == "__main__":
    main()
