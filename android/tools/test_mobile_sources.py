"""Verify Gradle source discovery independently of which components have migrated."""

import tempfile
import unittest
from pathlib import Path

from mobile_sources import android_references, kotlin_files


class MobileSourcesTest(unittest.TestCase):
    def test_compose_checks_include_ios_but_only_android_sources_count_as_r_references(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for module, sets in {
                "app": ("main", "test", "androidTest"),
                "shared": (
                    "commonMain",
                    "androidMain",
                    "iosMain",
                    "commonTest",
                    "iosTest",
                    "androidInstrumentedTest",
                    "androidHostTest",
                ),
            }.items():
                for source in sets:
                    path = root / module / "src" / source / "kotlin" / f"{source}.kt"
                    path.parent.mkdir(parents=True)
                    path.write_text(source, encoding="utf-8")
            self.assertCountEqual(
                ["main", "commonMain", "androidMain", "iosMain"],
                [path.stem for path in kotlin_files(root)],
            )
            self.assertCountEqual(["main", "commonMain", "androidMain"], android_references(root))
