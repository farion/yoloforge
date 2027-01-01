#!/usr/bin/env python3
import importlib.util
import os
from pathlib import Path
import tempfile
import unittest

spec = importlib.util.spec_from_file_location(
    "cleanup", Path(__file__).with_name("cleanup-deployment-cache.py")
)
cleanup = importlib.util.module_from_spec(spec)
spec.loader.exec_module(cleanup)


class CleanupTests(unittest.TestCase):
    def test_only_old_known_archives_outside_latest_two_builds_are_candidates(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            now = 30 * 86400
            expected = []
            for n in range(4):
                stage = root / "yoloforgeincoming" / f"local-build-v0.2.{n}-test"
                stage.mkdir(parents=True)
                archive = stage / f"yoloforge-server-v0.2.{n}-linux-x86_64.tar.gz"
                archive.write_bytes(b"package")
                (stage / "working-file.txt").write_text("preserve")
                os.utime(archive, (n * 86400, n * 86400))
                os.utime(stage, (n * 86400, n * 86400))
                if n < 2:
                    expected.append(archive)
            for area in ("runner/workspaces", "data", "postgres", "releases"):
                path = root / "yoloforge" / area
                path.mkdir(parents=True)
                (path / "yoloforge-server-v0.2.1-linux-x86_64.tar.gz").write_bytes(b"preserve")
            self.assertCountEqual(cleanup.expired_archives(root, now), expected)
            self.assertEqual(cleanup.expired_archives(root, 86400), [])

    def test_download_retention_is_per_package_kind_and_symlinks_are_excluded(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            downloads = root / "yoloforge" / "downloads"
            downloads.mkdir(parents=True)
            expected = []
            for kind in ("server", "runner"):
                for n in range(4):
                    path = downloads / f"{n:064x}-{kind}.tar.gz"
                    path.write_bytes(b"package")
                    os.utime(path, (n * 86400, n * 86400))
                    if n < 2:
                        expected.append(path)
            external = root / "outside"
            external.write_bytes(b"preserve")
            (downloads / f"{99:064x}-server.tar.gz").symlink_to(external)
            self.assertCountEqual(cleanup.expired_archives(root, 30 * 86400), expected)
            self.assertEqual(cleanup.expired_archives(root, 4 * 86400), [])
            self.assertCountEqual(
                cleanup.expired_archives(root, 4 * 86400, after_rollout=True), expected
            )
            self.assertEqual(external.read_bytes(), b"preserve")

    def test_images_retain_two_latest_and_every_container_reference(self):
        images = [
            {"Repository": "local/yoloforge-server", "Tag": str(n), "ID": f"sha256:{n}"}
            for n in range(5)
        ]
        self.assertEqual(
            cleanup.obsolete_images(images, ["sha256:3"]),
            ["local/yoloforge-server:2", "local/yoloforge-server:4"],
        )
        self.assertEqual(cleanup.obsolete_images(images[:1], []), [])

    def test_release_cleanup_retains_active_rollbacks_and_other_release_kind(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            releases = root / "yoloforge" / "releases"
            for prefix, binary in (("", "factoryd"), ("runner-", "factory-runner")):
                for n in range(5):
                    path = releases / f"{prefix}v0.2.{n}-x86_64-{n:012x}"
                    path.mkdir(parents=True)
                    (path / binary).touch()
                    os.utime(path, (n * 86400, n * 86400))
            active = (releases / "v0.2.0-x86_64-000000000000").resolve()
            obsolete = releases / "v0.2.1-x86_64-000000000001"
            self.assertEqual(cleanup.obsolete_releases(root, 10 * 86400, {active}), [obsolete])
            self.assertEqual(cleanup.obsolete_releases(root, 86400 + 1, {active}), [])
            self.assertEqual(
                cleanup.obsolete_releases(root, 86400 + 1, {active}, after_rollout=True),
                [obsolete],
            )


if __name__ == "__main__":
    unittest.main()
