#!/usr/bin/env python3
"""Inert direct-runner identity and upgrade fixtures; never restart a process."""

import importlib.util
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location(
    "local_release", Path(__file__).with_name("release-runner-local.py")
)
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)


class RunnerTests(unittest.TestCase):
    def test_uuid_launch_spellings_match_factory_canonical_identity(self):
        expected = b"12345678-abcd-4abc-8def-123456789abc"
        for value in (
            expected,
            expected.upper(),
            expected.replace(b"-", b""),
            b"{" + expected + b"}",
            b"urn:uuid:" + expected,
        ):
            for args in ([b"runner", b"--id", value], [b"runner", b"--id=" + value]):
                with self.subTest(args=args):
                    self.assertTrue(release.matches_runner_id(args, expected))
        for value in (
            b"12345678-abcd-4abc-8def-123456789abd",
            b"-" + expected,
            expected + b"-",
            b"{{" + expected + b"}}",
            b"urn:uuid:" + expected.replace(b"-", b""),
            b"\xff",
        ):
            with self.subTest(value=value):
                self.assertFalse(release.matches_runner_id([b"runner", b"--id", value], expected))
        self.assertFalse(
            release.matches_runner_id(
                [b"runner", b"--id", expected.upper(), b"--id", expected], expected
            )
        )

    def test_both_clap_id_forms_match_exactly_once(self):
        for args in ([b"runner", b"--id", b"expected"], [b"runner", b"--id=expected"]):
            self.assertTrue(release.matches_runner_id(args, b"expected"))
        for args in (
            [b"runner"],
            [b"runner", b"--id"],
            [b"runner", b"--id", b"other"],
            [b"runner", b"--id=other"],
            [b"runner", b"--id=expected-extra"],
            [b"runner", b"--id=expected", b"--id", b"other"],
            [b"runner", b"--id", b"expected", b"--id=expected"],
            [b"runner", b"--id="],
            [b"runner", b"--", b"--id", b"expected"],
            [b"runner", b"--other-id=expected"],
            [b"runner", b"--id", b"--", b"--id=expected"],
        ):
            self.assertFalse(release.matches_runner_id(args, b"expected"))

    def test_positional_ids_do_not_override_option_identity(self):
        self.assertTrue(
            release.matches_runner_id(
                [b"runner", b"--id=expected", b"--", b"--id=other"], b"expected"
            )
        )

    def test_deleted_annotation_requires_unlinked_inode_and_expected_name(self):
        with tempfile.TemporaryDirectory() as raw:
            binary = Path(raw) / "factory-runner"
            annotated = binary.with_name("factory-runner (deleted)")
            self.assertEqual(release.runner_binary(binary), binary)
            self.assertEqual(release.runner_binary(annotated, True), binary)
            for path, unlinked in ((annotated, False), (binary.with_name("other (deleted)"), True)):
                with self.assertRaises(ValueError):
                    release.runner_binary(path, unlinked)
            binary.symlink_to(Path(raw) / "unrelated")
            with self.assertRaises(ValueError):
                release.runner_binary(binary)
            with self.assertRaises(ValueError):
                release.runner_binary(annotated, True)

    def test_proc_identity_preserves_pidfd_argv_environment_and_cwd(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            binary = root / "factory-runner"
            binary.write_bytes(b"inert")
            proc = root / "123"
            proc.mkdir()
            (proc / "exe").symlink_to(binary)
            (proc / "cwd").symlink_to(root)
            (proc / "environ").write_bytes(b"FIXTURE=value=with=equals\0")
            for args in (
                [b"factory-runner", b"--id", b"expected"],
                [b"factory-runner", b"--id=expected"],
                [b"factory-runner", b"--id=wrong"],
            ):
                (proc / "cmdline").write_bytes(b"\0".join(args) + b"\0")
                with (
                    patch.dict(
                        os.environ,
                        {
                            "YOLOFORGE_RELEASE_RUNNER_PID": "123",
                            "FACTORY_RELEASE_RUNNER_ID": "expected",
                        },
                    ),
                    patch.object(release.os, "pidfd_open", return_value=42, create=True),
                    patch.object(release, "parent", return_value=123),
                    patch.object(release.os, "close") as close,
                ):
                    if args[-1] == b"--id=wrong":
                        with self.assertRaisesRegex(ValueError, "Release-Runner-ID"):
                            release.runner(root)
                        close.assert_called_once_with(42)
                    else:
                        fd, target, original, env, cwd = release.runner(root)
                        self.assertEqual((fd, target, original, cwd), (42, binary, args, root))
                        self.assertEqual(env, {b"FIXTURE": b"value=with=equals"})
                        close.assert_not_called()

    def test_proc_uuid_identity_keeps_original_restart_arguments(self):
        expected = b"12345678-abcd-4abc-8def-123456789abc"
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            binary = root / "factory-runner"
            binary.write_bytes(b"inert")
            proc = root / "123"
            proc.mkdir()
            (proc / "exe").symlink_to(binary)
            (proc / "cwd").symlink_to(root)
            (proc / "environ").write_bytes(b"FIXTURE=private\0")
            args = [b"factory-runner", b"--id", expected.replace(b"-", b"").upper()]
            (proc / "cmdline").write_bytes(b"\0".join(args) + b"\0")
            with (
                patch.dict(
                    os.environ,
                    {
                        "YOLOFORGE_RELEASE_RUNNER_PID": "123",
                        "FACTORY_RELEASE_RUNNER_ID": expected.decode(),
                    },
                ),
                patch.object(release.os, "pidfd_open", return_value=42, create=True),
                patch.object(release, "parent", return_value=123),
                patch.object(release.os, "close") as close,
            ):
                self.assertEqual(
                    release.runner(root), (42, binary, args, {b"FIXTURE": b"private"}, root)
                )
                close.assert_not_called()

    def test_wrong_parent_fails_before_reading_process_or_mutating_files(self):
        with (
            patch.dict(os.environ, {"YOLOFORGE_RELEASE_RUNNER_PID": "123"}),
            patch.object(release.os, "pidfd_open", return_value=42, create=True),
            patch.object(release, "parent", return_value=999),
            patch.object(release.os, "close") as close,
        ):
            with self.assertRaisesRegex(ValueError, "Elternprozess"):
                release.runner(Path("/does-not-exist"))
            close.assert_called_once_with(42)

    @unittest.skipUnless(Path("/proc/self/exe").exists(), "Linux procfs required")
    def test_deleted_executable_with_surviving_hardlink_recovers_installation_path(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            binary = root / "factory-runner"
            shutil.copyfile("/bin/sh", binary)
            binary.chmod(0o755)
            os.link(binary, root / "hardlink")
            # Wait for the copied executable to finish startup before unlinking it.
            # A renamed multi-call sleep may resolve its applet via /proc/self/exe.
            with subprocess.Popen(
                ["sh", "-c", "echo ready; read -r line"],
                executable=binary,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
            ) as process:
                self.assertEqual(process.stdout.readline(), b"ready\n")
                binary.unlink()
                executable = Path("/proc") / str(process.pid) / "exe"
                self.assertEqual(executable.stat().st_nlink, 1)
                self.assertEqual(
                    executable.readlink(), binary.with_name("factory-runner (deleted)")
                )
                with (
                    patch.dict(
                        os.environ,
                        {
                            "YOLOFORGE_RELEASE_RUNNER_PID": str(process.pid),
                            "FACTORY_RELEASE_RUNNER_ID": "expected",
                        },
                    ),
                    patch.object(release, "parent", return_value=process.pid),
                    patch.object(release, "matches_runner_id", return_value=True),
                ):
                    fd, target, *_ = release.runner()
                    os.close(fd)
                    self.assertEqual(target, binary)

    def test_proc_deleted_executable_distinguishes_literal_filename(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            binary = root / "factory-runner"
            binary.write_bytes(b"already replaced inert executable")
            proc = root / "123"
            proc.mkdir()
            executable = proc / "exe"
            executable.symlink_to(binary.with_name("factory-runner (deleted)"))
            (proc / "cwd").symlink_to(root)
            (proc / "cmdline").write_bytes(b"factory-runner\0--id\0expected\0")
            (proc / "environ").write_bytes(b"FIXTURE=private\0")
            for literal in (False, True):
                annotated = binary.with_name("factory-runner (deleted)")
                if literal:
                    annotated.write_bytes(b"literal executable name")
                with (
                    patch.dict(
                        os.environ,
                        {
                            "YOLOFORGE_RELEASE_RUNNER_PID": "123",
                            "FACTORY_RELEASE_RUNNER_ID": "expected",
                        },
                    ),
                    patch.object(release.os, "pidfd_open", return_value=42, create=True),
                    patch.object(release, "parent", return_value=123),
                    patch.object(release.os, "close") as close,
                ):
                    if not literal:
                        self.assertEqual(release.runner(root)[1], binary)
                        close.assert_not_called()
                    else:
                        with self.assertRaises(ValueError):
                            release.runner(root)
                        close.assert_called_once_with(42)

    def test_check_only_closes_pidfd_without_staging_or_signalling(self):
        with (
            patch.object(release, "runner", return_value=(42, None, None, None, None)),
            patch.object(release.os, "close") as close,
            patch.object(release.os, "open") as opening,
            patch.object(release.signal, "pidfd_send_signal", create=True) as signal,
        ):
            release.main("--check")
            close.assert_called_once_with(42)
            opening.assert_not_called()
            signal.assert_not_called()

    def test_schedule_and_copy_failure_use_only_inert_mocks(self):
        for failure in (False, True):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as raw:
                root = Path(raw)
                staged = root / "staged"
                staged.write_bytes(b"fixture")
                with (
                    patch.object(
                        release, "runner", return_value=(42, root / "factory-runner", [], {}, root)
                    ),
                    patch.object(release.os, "open", return_value=43),
                    patch.object(release.os, "close"),
                    patch.object(release.fcntl, "flock"),
                    patch.object(
                        release.tempfile,
                        "mkstemp",
                        side_effect=[(44, str(staged)), (45, str(root / "log"))],
                    ),
                    patch.object(
                        release.shutil,
                        "copyfile",
                        side_effect=OSError("copy failed") if failure else None,
                    ),
                    patch.object(release.os, "fork", return_value=1) as fork,
                    patch.object(release.signal, "pidfd_send_signal", create=True) as signal,
                    patch("builtins.print"),
                ):
                    if failure:
                        with self.assertRaisesRegex(OSError, "copy failed"):
                            release.main("fixture-source")
                        self.assertFalse(staged.exists())
                        fork.assert_not_called()
                    else:
                        release.main("fixture-source")
                        fork.assert_called_once()
                        self.assertTrue(staged.exists())
                    signal.assert_not_called()


class RunnerIdentityTests(unittest.TestCase):
    def test_running_and_replaced_binary_use_the_installation_path(self):
        destination = Path("/home/user/with spaces/factory-runner")
        for suffix in ("", " (deleted)"):
            for arguments in ([b"--id", b"release-runner"], [b"--id=release-runner"]):
                with self.subTest(suffix=suffix, arguments=arguments):
                    self.assertEqual(
                        release.runner_binary(
                            Path(str(destination) + suffix), unlinked=bool(suffix)
                        ),
                        destination,
                    )
                    self.assertTrue(
                        release.matches_runner_id(
                            [b"factory-runner", b"--server", b"http://localhost", *arguments],
                            b"release-runner",
                        )
                    )

    def test_other_executable_is_rejected_even_with_matching_id(self):
        for name in ("other", "other (deleted)", "factory-runner.old"):
            with self.subTest(name=name):
                with self.assertRaises(ValueError):
                    release.runner_binary(Path("/bin") / name, unlinked=True)

    def test_missing_wrong_duplicate_and_positional_ids_are_rejected(self):
        for arguments in (
            [],
            [b"--id"],
            [b"--id", b"other"],
            [b"--id=other"],
            [b"--id="],
            [b"--id", b"release-runner", b"--id=other"],
            [b"--id=release-runner", b"--id=release-runner"],
            [b"--", b"--id", b"release-runner"],
            [b"--other-id=release-runner"],
        ):
            with self.subTest(arguments=arguments):
                self.assertFalse(
                    release.matches_runner_id([b"factory-runner", *arguments], b"release-runner")
                )


if __name__ == "__main__":
    unittest.main()
