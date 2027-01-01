#!/usr/bin/env python3
"""Offline release cache, artifact handoff and product-selection tests."""

import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import preflight
import release_native as native

SPEC = importlib.util.spec_from_file_location(
    "release_check", Path(__file__).with_name("release-check.py")
)
release = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(release)
ROOT = Path(__file__).resolve().parents[1]


@unittest.skipUnless(os.name == "posix", "Release builders run on POSIX runners (native or WSL)")
class NativeTests(unittest.TestCase):
    def fixture_build(self, product="server", fail=False):
        root = Path(self.directory)
        source = root / "source"
        source.mkdir(exist_ok=True)
        code = source / "fixture.rs"
        code.write_text("exported source")
        os.utime(code, (1, 1))
        calls = []

        def run(command, **kwargs):
            calls.append(command)
            self.assertGreater(code.stat().st_mtime, 1)
            if fail:
                raise subprocess.CalledProcessError(101, command)
            if command[0] == "docker":
                mounts = [command[i + 1] for i, arg in enumerate(command) if arg == "-v"]
                target = Path(next(value[:-7] for value in mounts if value.endswith(":/build")))
                self.assertIn("image-sha", command)
                self.assertNotIn("factory-gui", command)
                self.assertIn("linux/amd64", command)
            else:
                target = Path(kwargs["env"]["CARGO_TARGET_DIR"])
                self.assertEqual(command[-2:], ["--target", "fixture-host"])
                for package in native.PRODUCTS[product]:
                    self.assertIn(package, command)
                self.assertNotIn("factoryd", command)
                self.assertNotIn("YOLOFORGE_BUNDLE_DIR", kwargs["env"])
                target = target / "fixture-host"
                target.mkdir(exist_ok=True)
            (target / "release").mkdir(exist_ok=True)
            for name in native.binaries(product):
                (target / "release" / name).write_bytes((name + str(len(calls))).encode())
            return subprocess.CompletedProcess(command, 0)

        return source, calls, run

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.directory = self.temp.name
        self.env = {"FACTORY_PROJECT_CACHE": self.directory}

    def test_warm_cache_reuses_exact_artifacts_and_cargo_paths_across_commits(self):
        source, calls, run = self.fixture_build()
        with (
            patch.object(native, "identity", return_value={"builder": "image-sha"}),
            patch.object(native.subprocess, "run", side_effect=run),
        ):
            first = native.build(source, self.directory, "a" * 40, "server", self.env)
            again = native.build(source, self.directory, "a" * 40, "server", self.env)
            self.assertEqual(first, again)
            self.assertEqual(len(calls), 1)
            second = native.build(source, self.directory, "b" * 40, "server", self.env)
        mounts = lambda cmd: [cmd[i + 1] for i, arg in enumerate(cmd) if arg == "-v"]
        self.assertEqual(mounts(calls[0]), mounts(calls[1]))
        self.assertNotEqual(first["directory"], second["directory"])
        self.assertEqual(native.verify(first, "a" * 40, "server"), Path(first["directory"]))
        self.assertNotEqual(first["files"], second["files"])
        self.assertTrue((Path(first["directory"]) / "receipt.json").is_file())

    def test_toolchain_changes_get_separate_caches(self):
        source, calls, run = self.fixture_build()
        with (
            patch.object(
                native,
                "identity",
                side_effect=[
                    {"builder": "image-sha", "version": "one"},
                    {"builder": "image-sha", "version": "two"},
                ],
            ),
            patch.object(native.subprocess, "run", side_effect=run),
        ):
            first = native.build(source, self.directory, "a" * 40, "server", self.env)
            second = native.build(source, self.directory, "a" * 40, "server", self.env)
        self.assertEqual(len(calls), 2)
        self.assertNotEqual(first["directory"], second["directory"])

    def test_corrupt_missing_and_foreign_artifacts_are_rejected_and_rebuilt(self):
        source, calls, run = self.fixture_build()
        with (
            patch.object(native, "identity", return_value={"builder": "image-sha"}),
            patch.object(native.subprocess, "run", side_effect=run),
        ):
            receipt = native.build(source, self.directory, "a" * 40, "server", self.env)
            with self.assertRaises(ValueError):
                native.verify(receipt, "b" * 40, "server")
            with self.assertRaises(ValueError):
                native.verify(receipt, "a" * 40, "local-runner")
            for damage in ("changed", "missing", "symlink"):
                binary = Path(receipt["directory"]) / "factoryd"
                binary.unlink()
                if damage == "changed":
                    binary.write_bytes(b"bad")
                elif damage == "symlink":
                    binary.symlink_to(source / "fixture.rs")
                with self.assertRaises(ValueError):
                    native.verify(receipt, "a" * 40, "server")
                receipt = native.build(source, self.directory, "a" * 40, "server", self.env)
                native.verify(receipt, "a" * 40, "server")
        self.assertEqual(len(calls), 4)

    def test_build_failure_publishes_no_artifact_receipt(self):
        source, _, run = self.fixture_build(fail=True)
        with (
            patch.object(native, "identity", return_value={"builder": "image-sha"}),
            patch.object(native.subprocess, "run", side_effect=run),
        ):
            with self.assertRaises(subprocess.CalledProcessError):
                native.build(source, self.directory, "a" * 40, "server", self.env)
        self.assertEqual(list(Path(self.directory).rglob("receipt.json")), [])

    def test_invalid_cached_receipts_are_rebuilt_not_left_stuck(self):
        source, calls, run = self.fixture_build()
        with (
            patch.object(native, "identity", return_value={"builder": "image-sha"}),
            patch.object(native.subprocess, "run", side_effect=run),
        ):
            receipt = native.build(source, self.directory, "a" * 40, "server", self.env)
            for content in ("{broken", "null", "[]", '{"files":null}'):
                (Path(receipt["directory"]) / "receipt.json").write_text(content)
                receipt = native.build(source, self.directory, "a" * 40, "server", self.env)
                native.verify(receipt, "a" * 40, "server")
        self.assertEqual(len(calls), 5)

    def test_local_desktop_build_uses_host_toolchain_and_runner_and_gui(self):
        self.env["YOLOFORGE_BUNDLE_DIR"] = "unrelated-old-runtime"
        source, calls, run = self.fixture_build("local-runner")
        with (
            patch.object(
                native, "identity", return_value={"builder": "host-rustc", "target": "fixture-host"}
            ),
            patch.object(native.subprocess, "run", side_effect=run),
        ):
            receipt = native.build(source, self.directory, "a" * 40, "local-runner", self.env)
        self.assertEqual(calls[0][0], "cargo")
        self.assertEqual(set(receipt["files"]), {"factory-runner", "yoloforge-gui"})
        self.assertEqual(native.PRODUCTS["local-runner"], ("factory-runner", "factory-gui"))

    def test_old_runner_only_artifacts_cannot_authorize_a_desktop_update(self):
        source, _, _ = self.fixture_build()
        binary = source / "factory-runner"
        binary.write_bytes(b"old runner")
        receipt = {
            "policy": native.POLICY,
            "commit": "a" * 40,
            "product": "local-runner",
            "directory": str(source),
            "files": {"factory-runner": native.digest(binary)},
        }
        with self.assertRaises(ValueError):
            native.verify(receipt, "a" * 40, "local-runner")

    def test_desktop_release_gate_keeps_gui_tests_without_adding_unselected_server_tests(self):
        commands = [
            command
            for _, command in preflight.checks(
                ["native"], packages=["factory-runner", "factory-gui"], release=True
            )
        ]
        tests = [command for command in commands if command[:2] == ["cargo", "test"]]
        self.assertTrue(any("factory-gui" in command for command in tests))
        self.assertFalse(
            any("factoryd" in command or "factory-cli" in command for command in tests)
        )

    def test_container_image_is_pulled_only_when_missing(self):
        for missing in (False, True):
            result = subprocess.CompletedProcess([], int(missing), stdout="image-sha linux/amd64\n")
            found = subprocess.CompletedProcess([], 0, stdout="image-sha linux/amd64\n")
            with (
                self.subTest(missing=missing),
                patch.object(
                    native.subprocess,
                    "run",
                    side_effect=[result, found, found] if missing else [found],
                ) as run,
            ):
                self.assertEqual(native.identity("server", self.env)["builder"], "image-sha")
                self.assertEqual(run.call_count, 3 if missing else 1)
                if missing:
                    self.assertEqual(run.call_args_list[1].args[0][:2], ["docker", "pull"])

    def test_wrong_cached_container_architecture_is_replaced_before_building(self):
        wrong = subprocess.CompletedProcess([], 0, stdout="wrong linux/arm64\n")
        correct = subprocess.CompletedProcess([], 0, stdout="image-sha linux/amd64\n")
        with patch.object(native.subprocess, "run", side_effect=[wrong, correct, correct]) as run:
            self.assertEqual(native.identity("server", self.env)["builder"], "image-sha")
            self.assertEqual(run.call_args_list[1].args[0][:2], ["docker", "pull"])

    def test_cache_lock_is_held_during_the_build(self):
        import fcntl

        source, _, run = self.fixture_build()

        def locked(command, **kwargs):
            (lock_path,) = Path(self.directory).rglob("build.lock")
            with lock_path.open("a") as another:
                with self.assertRaises(BlockingIOError):
                    fcntl.flock(another, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return run(command, **kwargs)

        with (
            patch.object(native, "identity", return_value={"builder": "image-sha"}),
            patch.object(native.subprocess, "run", side_effect=locked),
        ):
            native.build(source, self.directory, "a" * 40, "server", self.env)

    def test_android_only_gate_does_not_build_native_programs(self):
        with (
            patch.object(release, "git", side_effect=["a" * 40, self.directory]),
            patch.object(preflight, "check_commit", return_value=0) as check,
            patch.object(native, "build") as build,
            patch("sys.argv", ["release-check.py", "--scope", "source", "--scope", "android"]),
            patch("sys.stdout", new_callable=io.StringIO),
        ):
            release.main()
        self.assertFalse(check.call_args.kwargs["release_build"])
        build.assert_not_called()

    def test_gate_selects_products_builds_after_tests_and_requires_exact_artifacts(self):
        commit = "a" * 40
        source, _, _ = self.fixture_build()
        build_receipt = {"fixture": True}

        def check(actual, scopes, target, env, **kwargs):
            self.assertEqual(actual, commit)
            self.assertEqual(env["YOLOFORGE_RELEASE_PACKAGES"], "factory-runner factoryd")
            self.assertNotIn("release_build", kwargs)
            kwargs["release_action"](source, env)
            return 0

        with (
            patch.object(release, "git", side_effect=[commit, self.directory]),
            patch.object(preflight, "check_commit", side_effect=check),
            patch.object(native, "build", return_value=build_receipt) as build,
            patch("sys.argv", ["release-check.py", "--product", "server"]),
            patch("sys.stdout", new_callable=io.StringIO),
        ):
            release.main()
        self.assertEqual(build.call_count, 1)
        evidence = json.loads((Path(self.directory) / "yoloforge-release-check.json").read_text())
        self.assertEqual(evidence["products"], ["server"])
        for product, accepted in (("server", True), ("local-runner", False)):
            with (
                self.subTest(product=product),
                patch.object(release, "git", side_effect=[commit, self.directory]),
                patch.object(native, "verify", return_value=source) as verify,
                patch(
                    "sys.argv",
                    ["release-check.py", "--require", "--product", product, "--binaries", product],
                ),
                patch("sys.stdout", new_callable=io.StringIO) as output,
            ):
                if accepted:
                    release.main()
                    self.assertEqual(output.getvalue(), str(source) + "\n")
                    verify.assert_called_with(build_receipt, commit, product)
                else:
                    with self.assertRaises(SystemExit):
                        release.main()

    def test_failed_checks_do_not_build_or_leave_a_success_receipt(self):
        proof = Path(self.directory) / "yoloforge-release-check.json"
        proof.write_text('{"complete":true}')
        with (
            patch.object(release, "git", side_effect=["a" * 40, self.directory]),
            patch.object(preflight, "check_commit", return_value=1),
            patch.object(native, "build") as build,
            patch("sys.argv", ["release-check.py", "--product", "server"]),
        ):
            with self.assertRaises(SystemExit):
                release.main()
        build.assert_not_called()
        self.assertFalse(proof.exists())

    def test_server_plan_excludes_gui_but_keeps_service_free_domain_tests(self):
        commands = [
            command
            for _, command in preflight.checks(["native"], packages=["factoryd", "factory-runner"])
        ]
        for command in commands:
            self.assertNotIn("factory-gui", command)
            self.assertNotIn("--workspace", command)
        self.assertIn(
            [
                "cargo",
                "check",
                "--locked",
                "-p",
                "factoryd",
                "-p",
                "factory-runner",
                "--all-targets",
            ],
            commands,
        )
        self.assertTrue(any("factory-core" in command for command in commands))
        self.assertTrue(
            any("factoryd" in command and "stateless_" in command for command in commands)
        )

    def test_release_plan_compiles_only_needed_targets_without_duplicate_checks(self):
        for packages in (["factory-runner"], ["factoryd", "factory-runner"]):
            with self.subTest(packages=packages):
                plan = preflight.checks(preflight.SCOPES, packages=packages, release=True)
                commands = [command for _, command in plan]
                cargo_checks = [cmd for cmd in commands if cmd[:2] == ["cargo", "check"]]
                self.assertEqual(cargo_checks, [preflight.CORE_RUST_CHECK])
                self.assertTrue(any(cmd[:2] == ["cargo", "test"] for cmd in commands))
                self.assertEqual(any("factoryd" in cmd for cmd in commands), "factoryd" in packages)
                self.assertFalse(
                    any("factory-gui" in cmd or "--workspace" in cmd for cmd in commands)
                )
                self.assertFalse(any(":app:assembleDebug" in cmd for cmd in commands))
                self.assertTrue(any(":app:testDebugUnitTest" in cmd for cmd in commands))
                self.assertTrue(any(":app:lintDebug" in cmd for cmd in commands))
                self.assertEqual(len(commands), len({tuple(cmd) for cmd in commands}))

    def test_skip_tests_still_builds_and_cannot_authorize_a_tested_release(self):
        commit = "a" * 40
        source, _, _ = self.fixture_build()

        def check(actual, scopes, target, env, **kwargs):
            self.assertTrue(kwargs["skip_tests"])
            kwargs["release_action"](source, env)
            return 0

        with (
            patch.object(release, "git", side_effect=[commit, self.directory]),
            patch.object(preflight, "check_commit", side_effect=check),
            patch.object(native, "build", return_value={"fixture": True}) as build,
            patch("sys.argv", ["release-check.py", "--product", "local-runner", "--skip-tests"]),
            patch("sys.stdout", new_callable=io.StringIO),
        ):
            release.main()
        build.assert_called_once()
        evidence = json.loads((Path(self.directory) / "yoloforge-release-check.json").read_text())
        self.assertTrue(evidence["tests_skipped"])
        for skip in (False, True):
            with (
                self.subTest(skip=skip),
                patch.object(release, "git", side_effect=[commit, self.directory]),
                patch.object(native, "verify", return_value=source) as verify,
                patch(
                    "sys.argv",
                    [
                        "release-check.py",
                        "--require",
                        "--product",
                        "local-runner",
                        *(["--skip-tests"] if skip else []),
                    ],
                ),
                patch("sys.stdout", new_callable=io.StringIO),
            ):
                if skip:
                    release.main()
                    verify.assert_called_once()
                else:
                    with self.assertRaises(SystemExit):
                        release.main()
                    verify.assert_not_called()

    def test_server_rollout_does_not_probe_unrelated_host_storage(self):
        deploy = (ROOT / "scripts/deploy-local-main.sh").read_text()
        self.assertIn("--setenv=ANSIBLE_GATHER_SUBSET='!all,min'", deploy)
        self.assertIn('ANSIBLE_GATHER_SUBSET="!all,min" ansible-playbook', deploy)
        subprocess.run(["bash", "-n", str(ROOT / "scripts/deploy-local-main.sh")], check=True)

    def test_upload_and_runner_handoff_use_checked_binaries_not_another_build(self):
        upload = (ROOT / "scripts/build-upload-local.sh").read_text()
        factory = (ROOT / ".factory/release.sh").read_text()
        self.assertIn("--binaries server", upload)
        self.assertIn('--binaries "$binaries"', upload)
        self.assertNotIn("cargo build", upload)
        self.assertNotIn("cargo build", factory)
        self.assertIn("--binaries local-runner", factory)
        self.assertIn('"$runner_binaries/factory-runner"', factory)
        for path in [
            ".factory/release.sh",
            "scripts/deploy-local-main.sh",
            "scripts/build-upload-local.sh",
        ]:
            subprocess.run(["bash", "-n", str(ROOT / path)], check=True)


if __name__ == "__main__":
    unittest.main()
