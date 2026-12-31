#!/usr/bin/env python3
"""Generate platform icons from assets/icons (uv run --with pillow ...)."""

import base64
import hashlib
import io
import json
from pathlib import Path
import struct

from PIL import Image

ROOT = Path(__file__).resolve().parents[1]


def generate():
    transparent = ROOT / "assets/icons/yolosquarelogo.png"
    opaque = ROOT / "assets/icons/yoloforgelogoopaque.png"
    logo = Image.open(transparent).convert("RGBA")
    background = Image.open(opaque).convert("RGB")
    outputs = {}

    def png(image, size):
        data = io.BytesIO()
        image.resize((size, size), Image.Resampling.LANCZOS).save(data, format="PNG")
        return data.getvalue()

    outputs["deploy/yoloforge.png"] = png(logo, 256)
    ico = io.BytesIO()
    logo.save(ico, format="ICO", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
    outputs["deploy/yoloforge.ico"] = ico.getvalue()
    # Modern macOS PNG icon representations, including Retina sizes.
    chunks = []
    for kind, size in [
        (b"icp4", 16),
        (b"icp5", 32),
        (b"icp6", 64),
        (b"ic07", 128),
        (b"ic08", 256),
        (b"ic09", 512),
        (b"ic10", 1024),
    ]:
        image = png(logo, size)
        chunks.append(kind + struct.pack(">I", len(image) + 8) + image)
    data = b"".join(chunks)
    outputs["deploy/yoloforge.icns"] = b"icns" + struct.pack(">I", len(data) + 8) + data
    encoded = base64.b64encode(transparent.read_bytes()).decode("ascii")
    outputs["deploy/yoloforge.svg"] = (
        '<svg xmlns="http://www.w3.org/2000/svg" width="412" height="412" viewBox="0 0 412 412">'
        f'<image width="412" height="412" href="data:image/png;base64,{encoded}"/></svg>\n'
    ).encode()
    outputs["android/fastlane/metadata/android/de-DE/images/icon.png"] = png(background, 512)
    for name, data in outputs.items():
        path = ROOT / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    manifest = {
        "sources": {
            str(p.relative_to(ROOT)): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in (transparent, opaque)
        },
        "outputs": {name: hashlib.sha256(data).hexdigest() for name, data in outputs.items()},
    }
    (ROOT / "assets/icons/generated.json").write_text(json.dumps(manifest, indent=2) + "\n")


if __name__ == "__main__":
    generate()
