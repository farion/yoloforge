#!/usr/bin/env python3
"""Stage the pinned, dynamically linked libvips Windows web distribution.

Unix desktops use libvips-tools (Linux) or brew vips (macOS). No download occurs
inside a GUI process. Keep the upstream notices, headers and library files so
the LGPL library remains independently replaceable.
"""
import argparse
import hashlib
from pathlib import Path
import shutil
import tempfile
import urllib.request
import zipfile

VERSION = Path(__file__).with_name("libvips-version.txt").read_text(encoding="ascii").strip()
URL = f"https://github.com/libvips/build-win64-mxe/releases/download/v{VERSION}/vips-dev-x64-web-{VERSION}.zip"
SHA256 = "daf0c7323d890263dddc20bbaa769bd42d01a7c499b146accb805ae2727f69f5"


def install(destination):
    destination = Path(destination)
    if destination.exists():
        raise ValueError(f"Destination already exists: {destination}")
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="vips-stage-", dir=destination.parent) as temp:
        archive = Path(temp) / "vips.zip"
        urllib.request.urlretrieve(URL, archive)
        with archive.open("rb") as file:
            if hashlib.file_digest(file, "sha256").hexdigest() != SHA256:
                raise ValueError("libvips archive checksum mismatch")
        with zipfile.ZipFile(archive) as source:
            source.extractall(Path(temp) / "unpacked")
        roots = list((Path(temp) / "unpacked").iterdir())
        if len(roots) != 1 or not (roots[0] / "bin/vips.exe").is_file():
            raise ValueError("Unexpected libvips distribution layout")
        shutil.move(str(roots[0]), destination)
    return destination


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path)
    print(install(parser.parse_args().destination))
