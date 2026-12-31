#!/usr/bin/env python3
"""Database-free RTK distribution and archive-safety tests, without downloads."""

import hashlib
import importlib.util
import io
import json
from pathlib import Path
import tarfile
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("install_rtk", ROOT / "scripts/install-rtk.py")
RTK = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(RTK)


class Distribution(unittest.TestCase):
    def test_hash_verification(self):
        data = b"fixture"
        self.assertEqual(RTK.verified(data, hashlib.sha256(data).hexdigest()), data)
        with self.assertRaises(ValueError):
            RTK.verified(data, "0" * 64)

    def test_only_the_expected_binary_is_read(self):
        output = io.BytesIO()
        with tarfile.open(fileobj=output, mode="w:gz") as archive:
            for name in ("../../ignored", "rtk"):
                item = tarfile.TarInfo(name)
                item.size = len(b"fixture")
                archive.addfile(item, io.BytesIO(b"fixture"))
        self.assertEqual(RTK.executable(output.getvalue(), "fixture.tar.gz"), b"fixture")
        output = io.BytesIO()
        with zipfile.ZipFile(output, "w") as archive:
            archive.writestr("../../ignored", b"untrusted")
            archive.writestr("rtk.exe", b"fixture")
        self.assertEqual(RTK.executable(output.getvalue(), "fixture.zip"), b"fixture")

    def test_symlink_member_is_rejected(self):
        output = io.BytesIO()
        with tarfile.open(fileobj=output, mode="w:gz") as archive:
            item = tarfile.TarInfo("rtk")
            item.type = tarfile.SYMTYPE
            item.linkname = "/bin/sh"
            archive.addfile(item)
        with self.assertRaises(ValueError):
            RTK.executable(output.getvalue(), "fixture.tar.gz")

    def test_container_images_and_native_use_one_manifest(self):
        manifest = json.loads((ROOT / "crates/factory-opencode/rtk-distribution.json").read_text())
        self.assertEqual(len(manifest["targets"]), 5)
        for name in ("deploy/Dockerfile", "deploy/Dockerfile.runner", "deploy/package/Dockerfile"):
            text = (ROOT / name).read_text()
            self.assertIn("install-rtk.py --manifest /tmp/rtk-distribution.json", text)
            self.assertIn("ENV FACTORY_RTK_BIN=/usr/local/bin/rtk", text)


if __name__ == "__main__":
    unittest.main()
