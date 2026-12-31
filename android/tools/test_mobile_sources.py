"""Verify Gradle source discovery independently of which components have migrated."""

import tempfile
import unittest
from pathlib import Path

from mobile_sources import android_references, android_resources, kotlin_files


class MobileSourcesTest(unittest.TestCase):
    def test_android_host_and_shared_use_distinct_kotlin_file_facades(self):
        # A partial Compose migration can compile but shadow the other module's
        # FooKt facade at runtime. Reserve each package/file pair in one source set.
        owners = {}
        for folder in android_resources():
            sources = folder / "kotlin"
            for path in sources.rglob("*.kt"):
                name = path.relative_to(sources)
                self.assertNotIn(name, owners, f"{path} collides with {owners.get(name)}")
                owners[name] = path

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
