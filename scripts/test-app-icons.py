#!/usr/bin/env python3
"""Database-free checks of canonical branding assets."""

import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


class Icons(unittest.TestCase):
    def test_windows_package_check_rejects_missing_icon_resources(self):
        spec = importlib.util.spec_from_file_location(
            "native_icons", ROOT / "scripts/test-native-packages.py"
        )
        native = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(native)
        data = bytearray(512)
        data[:2] = b"MZ"
        struct.pack_into("<I", data, 0x3C, 64)
        data[64:68] = b"PE\0\0"
        struct.pack_into("<H", data, 70, 1)  # section count
        struct.pack_into("<H", data, 84, 160)  # optional header size
        struct.pack_into("<H", data, 88, 0x20B)  # PE32+
        struct.pack_into("<II", data, 216, 4096, 64)  # resource RVA/size
        struct.pack_into("<IIII", data, 256, 64, 4096, 64, 320)
        struct.pack_into("<HH", data, 332, 0, 2)
        struct.pack_into("<II", data, 336, 3, 0x80000030)
        struct.pack_into("<II", data, 344, 14, 0x80000040)
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "fixture.exe"
            path.write_bytes(data)
            native.check_windows_icon(path)
            struct.pack_into("<I", data, 344, 16)  # version resource, not group icon
            path.write_bytes(data)
            with self.assertRaisesRegex(ValueError, "Missing embedded"):
                native.check_windows_icon(path)

    def test_generated_assets_match_sources(self):
        manifest = json.loads((ROOT / "assets/icons/generated.json").read_text())
        for group in ("sources", "outputs"):
            for name, digest in manifest[group].items():
                with self.subTest(path=name):
                    self.assertEqual(hashlib.sha256((ROOT / name).read_bytes()).hexdigest(), digest)

    def test_checksummed_svg_bytes_survive_windows_checkout(self):
        svg = b'<svg xmlns="http://www.w3.org/2000/svg"/>\n'
        env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
        env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
        with tempfile.TemporaryDirectory() as directory:
            checkout = Path(directory)
            shutil.copyfile(ROOT / ".gitattributes", checkout / ".gitattributes")
            icon = checkout / "deploy/yoloforge.svg"
            icon.parent.mkdir()
            icon.write_bytes(svg)

            def git(*args):
                subprocess.run(
                    ["git", "-c", "core.autocrlf=true", *args],
                    cwd=checkout,
                    env=env,
                    check=True,
                    capture_output=True,
                )

            git("init")
            git("add", ".gitattributes", "deploy/yoloforge.svg")
            icon.unlink()
            git("checkout-index", "--all", "--force")
            self.assertEqual(icon.read_bytes(), svg)

    def test_store_icon_is_opaque_512px_png(self):
        data = (ROOT / "android/fastlane/metadata/android/de-DE/images/icon.png").read_bytes()
        self.assertEqual(data[:8], b"\x89PNG\r\n\x1a\n")
        self.assertEqual(struct.unpack(">II", data[16:24]), (512, 512))
        self.assertEqual(data[25], 2)  # RGB, no alpha.

    def test_windows_icon_has_small_and_large_sizes(self):
        data = (ROOT / "deploy/yoloforge.ico").read_bytes()
        reserved, kind, count = struct.unpack_from("<HHH", data)
        self.assertEqual((reserved, kind), (0, 1))
        sizes = {data[6 + i * 16] or 256 for i in range(count)}
        self.assertTrue({16, 32, 48, 256}.issubset(sizes))

    def test_macos_icon_contains_retina_representation(self):
        data = (ROOT / "deploy/yoloforge.icns").read_bytes()
        self.assertEqual(data[:4], b"icns")
        self.assertEqual(struct.unpack(">I", data[4:8])[0], len(data))
        self.assertIn(b"ic10", data)


if __name__ == "__main__":
    unittest.main()
