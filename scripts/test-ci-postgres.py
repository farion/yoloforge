#!/usr/bin/env python3
"""Offline regression tests for the CI PostgreSQL launcher."""
import hashlib
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch


spec = importlib.util.spec_from_file_location(
    "ci_postgres", Path(__file__).with_name("with-test-postgres.py")
)
launcher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(launcher)


class PostgresLauncherTests(unittest.TestCase):
    def test_checksum_rejects_modified_bundle(self):
        with tempfile.TemporaryDirectory() as directory:
            archive = Path(directory) / "bundle.tar.gz"
            archive.write_bytes(b"pinned bytes")
            digest = hashlib.sha256(archive.read_bytes()).hexdigest()
            launcher.verify_archive(archive, digest)
            archive.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "checksum mismatch"):
                launcher.verify_archive(archive, digest)

    def test_unsupported_target_never_downloads(self):
        with patch.object(launcher.urllib.request, "urlopen") as download:
            with self.assertRaises(KeyError):
                launcher.archive_for("unsupported-target")
            download.assert_not_called()


if __name__ == "__main__":
    unittest.main()
