#!/usr/bin/env python3
"""Offline local-runner identity checks; never stop or deploy a runner."""
import importlib.util
from pathlib import Path
import unittest


spec = importlib.util.spec_from_file_location(
    "release_runner_local", Path(__file__).with_name("release-runner-local.py"))
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)


class RunnerIdentityTests(unittest.TestCase):
    def test_running_and_replaced_binary_use_the_installation_path(self):
        destination = Path("/home/user/with spaces/factory-runner")
        for suffix in ("", " (deleted)"):
            for arguments in ([b"--id", b"release-runner"], [b"--id=release-runner"]):
                with self.subTest(suffix=suffix, arguments=arguments):
                    self.assertEqual(release.runner_binary(
                        Path(str(destination) + suffix),
                        [b"factory-runner", b"--server", b"http://localhost", *arguments],
                        b"release-runner"), destination)

    def test_other_executable_is_rejected_even_with_matching_id(self):
        for name in ("other", "other (deleted)", "factory-runner.old"):
            with self.subTest(name=name):
                with self.assertRaisesRegex(ValueError, "kein factory-runner"):
                    release.runner_binary(Path("/bin") / name,
                                          [b"factory-runner", b"--id", b"release-runner"],
                                          b"release-runner")

    def test_missing_wrong_duplicate_and_positional_ids_are_rejected(self):
        for arguments in (
                [], [b"--id"], [b"--id", b"other"], [b"--id=other"], [b"--id="],
                [b"--id", b"release-runner", b"--id=other"],
                [b"--id=release-runner", b"--id=release-runner"],
                [b"--", b"--id", b"release-runner"],
                [b"--other-id=release-runner"]):
            with self.subTest(arguments=arguments):
                with self.assertRaisesRegex(ValueError, "Release-Runner-ID"):
                    release.runner_binary(Path("/bin/factory-runner (deleted)"),
                                          [b"factory-runner", *arguments], b"release-runner")


if __name__ == "__main__":
    unittest.main()
