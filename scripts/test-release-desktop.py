#!/usr/bin/env python3
"""Inert desktop deployment fixtures: no GUI, runner, SSH or build is started."""

import base64
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import release_gui_local as gui
import release_native as native
import release_windows as windows

ROOT = Path(__file__).resolve().parents[1]
COMMIT = "a" * 40


class ReleaseFormTests(unittest.TestCase):
    def test_exact_checkbox_labels_order_and_existing_attribute_keys(self):
        manifest = json.loads((ROOT / ".factory/release.json").read_text())
        checkboxes = [field for field in manifest["attributes"] if field["kind"] == "checkbox"]
        self.assertEqual(
            [(field["key"], field["label"]) for field in checkboxes],
            [
                ("DEPLOY_RS9TM", "Deploy Factory on RS9TM"),
                ("DEPLOY_RUNNER_LOCAL", "Deploy Runner and GUI on Laptop/Linux"),
                ("DEPLOY_WINDOWS", "Deploy Runner and GUI on Windows"),
                ("DEPLOY_PLAY_INTERNAL", "Deploy on Google Play"),
                ("PUSH_GITHUB", "Push to Github"),
                ("SKIP_TESTS", "Skip Tests"),
            ],
        )
        self.assertTrue(all(field["default"] is False for field in checkboxes))
        self.assertTrue(any(field["key"] == "RESUME_TAG" for field in manifest["attributes"]))


class LinuxDesktopTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.binary = self.root / "install/yoloforge-gui"
        self.binary.parent.mkdir()
        self.binary.write_bytes(b"old gui")
        self.proc = self.root / "proc"
        self.proc.mkdir()

    def running(self, pid=123):
        directory = self.proc / str(pid)
        directory.mkdir()
        (directory / "exe").symlink_to(self.binary)
        (directory / "cwd").symlink_to(self.binary.parent)
        (directory / "cmdline").write_bytes(b"yoloforge-gui\0--server\0https://factory.example\0")
        (directory / "environ").write_bytes(b"WAYLAND_DISPLAY=wayland-0\0LANG=de_DE.UTF-8\0")
        return directory

    def test_running_gui_retains_its_installation_arguments_environment_and_cwd(self):
        self.running()
        with (
            patch.object(gui.os, "pidfd_open", return_value=42) as opened,
            patch.object(gui.os, "close") as closed,
        ):
            fd, binary, argv, env, cwd = gui.desktop(self.proc)
        opened.assert_called_once_with(123)
        closed.assert_not_called()
        self.assertEqual((fd, binary, cwd), (42, self.binary, self.binary.parent))
        self.assertEqual(argv, [b"yoloforge-gui", b"--server", b"https://factory.example"])
        self.assertEqual(env[b"WAYLAND_DISPLAY"], b"wayland-0")

    def test_ambiguous_guis_close_all_handles_without_selecting_an_installation(self):
        self.running(123)
        self.running(456)
        with (
            patch.object(gui.os, "pidfd_open", side_effect=[42, 43]),
            patch.object(gui.os, "close") as close,
        ):
            with self.assertRaisesRegex(ValueError, "Several Linux GUIs"):
                gui.desktop(self.proc)
        self.assertEqual(sorted(call.args[0] for call in close.call_args_list), [42, 43])
        self.assertEqual(self.binary.read_bytes(), b"old gui")

    def test_closed_gui_uses_the_installed_runner_sibling_without_starting_it(self):
        runner = self.proc / "789"
        runner.mkdir()
        (runner / "exe").symlink_to(self.binary.with_name("factory-runner"))
        with patch.dict(os.environ, {"YOLOFORGE_RELEASE_RUNNER_PID": "789"}):
            identity = gui.desktop(self.proc)
        self.assertEqual(identity, (None, self.binary, [], {}, None))

    def test_staged_files_are_executable_and_installed_after_normal_gui_exit(self):
        source = self.root / "new"
        source.write_bytes(b"new gui")
        staged = gui.stage(source, self.binary)
        self.assertEqual(staged.stat().st_mode & 0o777, 0o755)
        runner = self.root / "staged-runner"
        runner.write_bytes(b"new runner")
        argv = [b"yoloforge-gui", b"--server", b"https://factory.example"]
        env = {b"WAYLAND_DISPLAY": b"wayland-0"}
        identity = (42, self.binary, argv, env, self.binary.parent)
        with (
            patch.object(gui.signal, "pidfd_send_signal") as stop,
            patch.object(gui.select, "select", side_effect=[([], [], []), ([42], [], [])]),
            patch.object(gui.subprocess, "Popen") as start,
        ):
            gui.apply_update(identity, staged, runner)
        stop.assert_called_once_with(42, gui.signal.SIGTERM)
        self.assertEqual(self.binary.read_bytes(), b"new gui")
        self.assertEqual(self.binary.with_name("factory-runner").read_bytes(), b"new runner")
        start.assert_called_once_with(
            argv, executable=self.binary, cwd=self.binary.parent, env=env, start_new_session=True
        )

    def test_gui_shutdown_timeout_preserves_both_installed_binaries(self):
        source = self.root / "staged"
        source.write_bytes(b"new gui")
        runner = self.binary.with_name("factory-runner")
        runner.write_bytes(b"old runner")
        companion = self.root / "new-runner"
        companion.write_bytes(b"new runner")
        with (
            patch.object(gui.signal, "pidfd_send_signal"),
            patch.object(gui.select, "select", return_value=([], [], [])),
            patch.object(gui.subprocess, "Popen") as start,
        ):
            with self.assertRaisesRegex(RuntimeError, "did not close"):
                gui.apply_update((42, self.binary, [], {}, None), source, companion)
        self.assertEqual(self.binary.read_bytes(), b"old gui")
        self.assertEqual(runner.read_bytes(), b"old runner")
        start.assert_not_called()

    def test_closed_gui_is_updated_without_starting_a_previously_stopped_service(self):
        source = self.root / "staged"
        source.write_bytes(b"new gui")
        with (
            patch.object(gui.signal, "pidfd_send_signal") as stop,
            patch.object(gui.subprocess, "Popen") as start,
        ):
            gui.apply_update((None, self.binary, [], {}, None), source)
        stop.assert_not_called()
        start.assert_not_called()
        self.assertEqual(self.binary.read_bytes(), b"new gui")

    def test_gui_closed_during_the_handoff_delay_is_not_reopened(self):
        source = self.root / "staged"
        source.write_bytes(b"new gui")
        with (
            patch.object(gui.select, "select", return_value=([42], [], [])),
            patch.object(gui.signal, "pidfd_send_signal") as stop,
            patch.object(gui.subprocess, "Popen") as start,
        ):
            gui.apply_update((42, self.binary, [], {}, None), source)
        stop.assert_not_called()
        start.assert_not_called()
        self.assertEqual(self.binary.read_bytes(), b"new gui")

    def test_deleted_annotation_never_retargets_a_literal_executable_name(self):
        directory = self.running()
        (directory / "exe").unlink()
        annotated = self.binary.with_name("yoloforge-gui (deleted)")
        annotated.write_bytes(b"unexpected literal executable")
        (directory / "exe").symlink_to(annotated)
        with (
            patch.object(gui.os, "pidfd_open", return_value=42),
            patch.object(gui.os, "close") as close,
        ):
            with self.assertRaisesRegex(ValueError, "unexpected literal name"):
                gui.desktop(self.proc)
        close.assert_called_once_with(42)


class WindowsDesktopTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.env = {"FACTORY_PROJECT_CACHE": str(self.root)}
        self.payload = {
            "factory-runner.exe": b"windows runner",
            "yoloforge-gui.exe": b"windows gui",
        }
        self.built = {
            "commit": COMMIT,
            "builder": "native MSVC compiler",
            "directory": "C:\\Users\\fixture user\\AppData\\Local\\YoloForge\\releases\\artifacts\\"
            + COMMIT,
            "files": {
                name: hashlib.sha256(data).hexdigest() for name, data in self.payload.items()
            },
        }
        self.commands = []

    def transfer(self, command, **kwargs):
        self.commands.append(command)
        if command[0] == "scp":
            Path(command[-1]).write_bytes(self.payload[Path(command[-1]).name])
        return subprocess.CompletedProcess(command, 0)

    def build(self, result=None):
        with (
            patch.object(
                windows,
                "remote",
                side_effect=[
                    {"repository": "C:\\Users\\fixture user\\release\\source.git"},
                    result or self.built,
                ],
            ),
            patch.object(windows.subprocess, "run", side_effect=self.transfer),
        ):
            return windows.build(self.root, self.root, COMMIT, self.env)

    def test_windows_uses_native_git_and_retrieves_only_the_two_checked_executables(self):
        receipt = self.build()
        directory = native.verify(receipt, COMMIT, "windows-desktop")
        self.assertEqual([cmd[0] for cmd in self.commands], ["git", "scp", "scp"])
        push = self.commands[0]
        self.assertIn(f"{COMMIT}:refs/heads/releases/{COMMIT}", push)
        self.assertIn("win:C:/Users/fixture user/release/source.git", push)
        self.assertNotIn("--force", push)
        self.assertNotIn("--no-verify", push)
        for name, data in self.payload.items():
            self.assertEqual((directory / name).read_bytes(), data)
        self.assertEqual(receipt["remote_directory"], self.built["directory"])

    def test_changed_remote_artifacts_do_not_publish_a_success_receipt(self):
        built = {**self.built, "files": {name: "0" * 64 for name in self.payload}}
        with self.assertRaisesRegex(ValueError, "missing or changed"):
            self.build(built)
        self.assertEqual(list(self.root.rglob("receipt.json")), [])

    def test_wrong_commit_or_missing_gui_is_rejected_before_copy_or_install(self):
        for changed in (
            {**self.built, "commit": "b" * 40},
            {**self.built, "files": {"factory-runner.exe": "0" * 64}},
        ):
            with self.subTest(changed=changed):
                self.commands.clear()
                with self.assertRaisesRegex(ValueError, "different commit/product"):
                    self.build(changed)
                self.assertEqual(len(self.commands), 1)

    def test_install_requires_local_integrity_and_a_completed_remote_update(self):
        receipt = self.build()
        directory = Path(receipt["directory"])
        with patch.object(windows, "remote", return_value={"installed": COMMIT}) as remote:
            windows.install(directory, COMMIT)
        self.assertEqual(remote.call_args.args, ("Install",))
        self.assertEqual(remote.call_args.kwargs["Commit"], COMMIT)
        expected = json.loads(base64.b64decode(remote.call_args.kwargs["Expected"]))
        self.assertEqual(expected, self.built["files"])
        for result in ({}, {"installed": "b" * 40}):
            with patch.object(windows, "remote", return_value=result):
                with self.assertRaisesRegex(ValueError, "did not finish"):
                    windows.install(directory, COMMIT)
        (directory / "yoloforge-gui.exe").write_bytes(b"corrupt")
        with patch.object(windows, "remote") as remote:
            with self.assertRaisesRegex(ValueError, "missing or changed"):
                windows.install(directory, COMMIT)
        remote.assert_not_called()

    def test_powershell_transport_quotes_parameters_and_propagates_ssh_errors(self):
        with patch.object(
            windows.subprocess,
            "run",
            return_value=subprocess.CompletedProcess([], 0, stdout='{"repository":"fixture"}'),
        ) as run:
            self.assertEqual(windows.remote("Build", Commit="a'b"), {"repository": "fixture"})
        command = run.call_args.args[0]
        script = base64.b64decode(command[-1].split()[-1]).decode("utf-16le")
        self.assertIn("-Commit 'a''b'", script)
        self.assertIn("-o", command)
        self.assertIn("BatchMode=yes", command)
        self.assertTrue(run.call_args.kwargs["check"])
        self.assertEqual(run.call_args.kwargs["stdin"], subprocess.DEVNULL)
        self.assertLess(len(command[-1]), 30000)
        self.assertEqual(run.call_args.kwargs["timeout"], 3600)
        with patch.object(
            windows.subprocess, "run", side_effect=subprocess.CalledProcessError(255, ["ssh"])
        ):
            with self.assertRaises(subprocess.CalledProcessError):
                windows.check()
        with patch.object(
            windows.subprocess, "run", side_effect=subprocess.TimeoutExpired(["ssh"], 45)
        ) as run:
            with self.assertRaises(subprocess.TimeoutExpired):
                windows.check()
        self.assertEqual(run.call_args.kwargs["timeout"], 45)

    def test_windows_product_dispatch_uses_the_remote_native_builder(self):
        with patch.object(windows, "build", return_value={"fixture": True}) as build:
            self.assertEqual(
                native.build(self.root, self.root, COMMIT, "windows-desktop", self.env),
                {"fixture": True},
            )
        build.assert_called_once_with(self.root, self.root, COMMIT, self.env)


if __name__ == "__main__":
    unittest.main()
