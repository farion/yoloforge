#!/usr/bin/env python3
"""Install the Factory's checksum-pinned RTK OSS, without global agent hooks."""

import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import tarfile
import tempfile
import urllib.request
import zipfile


def verified(data, expected):
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError("RTK checksum differs from the Factory pin")
    return data


def executable(data, asset):
    if asset.endswith(".zip"):
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            info = archive.getinfo("rtk.exe")
            if info.file_size > 64 * 1024 * 1024:
                raise ValueError("RTK binary exceeds size budget")
            return archive.read(info)
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as archive:
        info = archive.getmember("rtk")
        if not info.isfile() or info.size > 64 * 1024 * 1024:
            raise ValueError("Invalid RTK archive member")
        return archive.extractfile(info).read()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument("--directory", type=Path, required=True)
    args = parser.parse_args()
    manifest = json.loads(args.manifest.read_text())
    system = {"Darwin": "macos", "Windows": "windows"}.get(
        platform.system(), platform.system().lower()
    )
    arch = {"AMD64": "x86_64", "arm64": "aarch64"}.get(platform.machine(), platform.machine())
    pin = manifest["targets"][f"{system}-{arch}"]
    url = f"https://github.com/rtk-ai/rtk/releases/download/v{manifest['version']}/{pin['asset']}"
    with urllib.request.urlopen(url, timeout=120) as response:
        data = response.read(64 * 1024 * 1024 + 1)
    if len(data) > 64 * 1024 * 1024:
        raise ValueError("RTK archive exceeds download budget")
    binary = verified(
        executable(verified(data, pin["archive_sha256"]), pin["asset"]), pin["binary_sha256"]
    )
    args.directory.mkdir(parents=True, exist_ok=True)
    target = args.directory / ("rtk.exe" if system == "windows" else "rtk")
    with tempfile.NamedTemporaryFile(dir=args.directory, delete=False) as staged:
        path = Path(staged.name)
        try:
            staged.write(binary)
            staged.flush()
            os.fsync(staged.fileno())
        except BaseException:
            path.unlink()
            raise
    try:
        path.chmod(0o755)
        os.replace(path, target)
    finally:
        path.unlink(missing_ok=True)
    print(f"Installed RTK OSS {manifest['version']} at {target}")


if __name__ == "__main__":
    main()
