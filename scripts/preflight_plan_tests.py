"""Preflight plan, integration policy and quick-check execution tests."""

import io
from contextlib import contextmanager
from pathlib import Path
import re
import tempfile
import unittest
from unittest.mock import patch

import preflight


@contextmanager
def quick_source(rust_files=("fixture.rs",)):
    with tempfile.TemporaryDirectory() as raw:
        root = Path(raw)
        for name in rust_files:
            (root / name).write_text("fn syntax_is_checked() {}\n", encoding="utf-8")
        yield root


class PreflightPlanTests:
    def test_scopes_partition_the_default_plan(self):
        combined = [item for scope in preflight.SCOPES for item in preflight.checks([scope])]
        self.assertEqual(preflight.checks(preflight.SCOPES), combined)

    def test_integration_keeps_source_checks_without_java(self):
        fast = preflight.source_checks()
        self.assertEqual(
            [cmd[1] for cmd in fast],
            [
                "android/tools/check_kotlin_size.py",
                "-m",
                "scripts/test-loc-histogram.py",
                "scripts/loc-histogram.py",
                "scripts/test-event-replay-rust.py",
                "scripts/generate-native-archive.py",
                "scripts/test-read-boundaries.py",
                "docs/api/generate.py",
                "-m",
                "scripts/generate-intent-states.py",
            ],
        )
        self.assertIn("android/tools", fast[1])
        self.assertTrue(all(cmd[0] == preflight.sys.executable for cmd in fast))
        self.assertNotIn("--verify-java", fast[-1])
        self.assertIn((False, fast[-1]), preflight.checks(preflight.SCOPES))
        self.assertFalse(
            any(
                "--verify-java" in command for _, command in preflight.checks(("source", "native"))
            ),
            "Native releases must not require Android's Java toolchain",
        )

    def test_source_gate_enforces_rust_and_python_size_in_quick_integration_and_ci_checks(self):
        gate = [
            preflight.sys.executable,
            "scripts/loc-histogram.py",
            "--languages",
            "Rust",
            "Python",
            "--check-limit",
        ]
        self.assertIn(gate, preflight.source_checks())
        self.assertIn((False, gate), preflight.checks(["source"]))
        self.assertIn((False, gate), preflight.checks(preflight.SCOPES, release=True))
        # Quick and integration paths both execute this same source plan.
        with patch.object(preflight.subprocess, "run") as run:
            run.return_value.returncode = 0
            with patch("sys.stdout", new_callable=io.StringIO):
                self.assertEqual(preflight.integration_source(Path("."), {}), 0)
            self.assertIn(
                preflight.source_command(gate, Path(".")),
                [call.args[0] for call in run.call_args_list],
            )

    def test_integration_requires_both_branches_to_pass(self):
        for source, contracts in [(0, 0), (1, 0), (0, 1), (1, 2)]:
            with (
                self.subTest(source=source, contracts=contracts),
                patch.object(preflight, "integration_source", return_value=source) as source_check,
                patch.object(
                    preflight, "integration_contracts", return_value=contracts
                ) as contract_check,
                patch("sys.stdout", new_callable=io.StringIO) as log,
            ):
                self.assertEqual(preflight.run_integration(Path("."), {}), max(source, contracts))
                source_check.assert_called_once()
                contract_check.assert_called_once()
                self.assertEqual("PASSED" in log.getvalue(), source == contracts == 0)

    def test_core_compiler_gate_is_preserved_in_native_release_partition(self):
        from unittest.mock import Mock

        command = [*preflight.CORE_RUST_CHECK, "--target", "fixture"]
        self.assertIn((False, command), preflight.checks(["native"], "fixture"))
        for code in (0, 101):
            process = Mock(stdout=io.StringIO("compiler diagnostic\n"))
            process.wait.return_value = code
            with (
                self.subTest(code=code),
                patch.object(preflight, "checks", return_value=[(False, command)]),
                patch.object(preflight.subprocess, "Popen", return_value=process) as run,
                patch("sys.stdout", new_callable=io.StringIO),
            ):
                self.assertEqual(
                    preflight.run_checks(Path("."), ["native"], "fixture", {}), bool(code)
                )
                self.assertEqual(
                    run.call_args.kwargs["env"]["CARGO_ENCODED_RUSTFLAGS"], "-Dwarnings"
                )

    def test_workspace_and_release_compile_targets_reject_warnings(self):
        from unittest.mock import Mock

        commands = [
            command
            for release in (False, True)
            for android, command in preflight.checks(["native"], release=release)
            if command[:2] == ["cargo", "check"]
        ]
        self.assertTrue(any("--workspace" in command for command in commands))
        for command in commands:
            for code in (0, 101):
                process = Mock(stdout=io.StringIO("compiler diagnostic\n"))
                process.wait.return_value = code
                with (
                    self.subTest(command=command, code=code),
                    patch.object(preflight, "checks", return_value=[(False, command)]),
                    patch.object(preflight.subprocess, "Popen", return_value=process) as run,
                    patch("sys.stdout", new_callable=io.StringIO),
                ):
                    self.assertEqual(
                        preflight.run_checks(Path("."), ["native"], None, {}), bool(code)
                    )
                    self.assertEqual(
                        run.call_args.kwargs["env"]["CARGO_ENCODED_RUSTFLAGS"], "-Dwarnings"
                    )

    def test_warning_gate_preserves_existing_compiler_flags(self):
        from unittest.mock import Mock

        command = ["cargo", "check", "--locked", "--workspace", "--all-targets"]
        for env, flags in [
            ({"RUSTFLAGS": '--cfg "feature=custom"'}, "--cfg\x1ffeature=custom"),
            ({"CARGO_ENCODED_RUSTFLAGS": "-C\x1ftarget-cpu=native"}, "-C\x1ftarget-cpu=native"),
            ({"CARGO_ENCODED_RUSTFLAGS": "", "RUSTFLAGS": "--invalid"}, ""),
        ]:
            process = Mock(stdout=io.StringIO(""))
            process.wait.return_value = 0
            with (
                self.subTest(env=env),
                patch.object(preflight, "checks", return_value=[(False, command)]),
                patch.object(preflight.subprocess, "Popen", return_value=process) as run,
                patch("sys.stdout", new_callable=io.StringIO),
            ):
                self.assertEqual(preflight.run_checks(Path("."), ["native"], None, env), 0)
                expected = (flags + "\x1f" if flags else "") + "-Dwarnings"
                self.assertEqual(run.call_args.kwargs["env"]["CARGO_ENCODED_RUSTFLAGS"], expected)

    def test_integration_contracts_do_not_compile_and_reject_bad_inputs(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            (root / "Cargo.toml").write_text('[workspace.package]\nversion = "1.2.3"\n')
            lock = root / "Cargo.lock"
            lock.write_text('[[package]]\nname = "fixture"\nversion = "1.2.3"\n')
            (root / "crate.toml").write_text(
                '[package]\nname = "fixture"\nversion.workspace = true\n'
            )
            script = root / "fixture.py"
            script.write_text("pass\n")
            files = b"Cargo.toml\0Cargo.lock\0crate.toml\0fixture.py\0"
            with (
                patch.object(preflight.subprocess, "check_output", return_value=files),
                patch.object(preflight.subprocess, "run") as run,
                patch("sys.stdout", new_callable=io.StringIO),
            ):
                self.assertEqual(
                    preflight.integration_step(preflight.integration_contracts, root, {}), 0
                )
                lock.write_text('[[package]]\nname = "fixture"\nversion = "1.2.2"\n')
                self.assertEqual(
                    preflight.integration_step(preflight.integration_contracts, root, {}), 1
                )
                script.write_text("def broken(\n")
                self.assertEqual(
                    preflight.integration_step(preflight.integration_contracts, root, {}), 1
                )
                run.assert_not_called()

    def test_build_cache_is_ignored_without_hiding_source(self):
        import subprocess

        root = Path(__file__).resolve().parents[1]
        with tempfile.TemporaryDirectory() as raw:
            checkout = Path(raw)
            env = preflight.check_environment()
            subprocess.run(["git", "init", "--quiet"], cwd=checkout, env=env, check=True)
            (checkout / ".gitignore").write_bytes((root / ".gitignore").read_bytes())
            paths = [
                ".build-cache/tools/python/python.exe",
                ".build-cache/chat-reference-tests/debug/build/dependency/out/lib.rlib",
                ".factory/android-sdk/platforms/android-36/android.jar",
                ".factory/image-jdk/lib/modules",
                ".factory/image-tools/python3.exe",
                ".factory/image-java-temp/fonts/a.ttf",
                ".factory/image-runtime/vips.dll",
                ".image-viewer-tests.log",
                "android/app/hs_err_pid123.log",
                ".factory/validate.sh",
                "crates/factoryd/src/lib.rs",
                "scripts/install-image-runtime.py",
            ]
            result = subprocess.run(
                ["git", "-c", "core.excludesFile=", "check-ignore", "--no-index", "-z", "--stdin"],
                input=("\0".join(paths) + "\0").encode(),
                capture_output=True,
                cwd=checkout,
                env=env,
                check=True,
            )
            self.assertEqual(result.stdout.decode().rstrip("\0").split("\0"), paths[:-3])

    def test_integration_rejects_force_added_toolchains_before_reading_contents(self):
        for name in (
            ".factory/android-sdk/platforms/android.jar",
            ".factory/image-jdk/lib/modules",
            ".factory/image-java-temp/fonts/test.ttf",
            ".factory/image-tools/python3.exe",
            ".factory/image-runtime/vips.dll",
        ):
            with (
                self.subTest(name=name),
                patch.object(
                    preflight.subprocess, "check_output", return_value=name.encode() + b"\0"
                ),
            ):
                with self.assertRaisesRegex(ValueError, "local toolchains"):
                    preflight.integration_contracts(Path("."), {})

    def test_integration_rejects_tracked_build_cache_even_when_missing_on_disk(self):
        for name in (
            ".build-cache",
            ".build-cache/tools/python/python.exe",
            ".build-cache/chat-reference-tests/debug/build/dependency/out/lib.rlib",
        ):
            with (
                self.subTest(name=name),
                patch.object(
                    preflight.subprocess, "check_output", return_value=name.encode() + b"\0"
                ),
                patch("sys.stdout", new_callable=io.StringIO) as log,
            ):
                self.assertEqual(
                    preflight.integration_step(preflight.integration_contracts, Path("."), {}), 1
                )
                self.assertIn("generated build cache must not be tracked", log.getvalue())

    def test_integration_missing_executable_is_a_tooling_error(self):
        with (
            patch.object(
                preflight.subprocess, "check_output", side_effect=FileNotFoundError("git")
            ),
            patch("sys.stdout", new_callable=io.StringIO) as log,
        ):
            self.assertEqual(
                preflight.integration_step(preflight.integration_contracts, Path("."), {}), 2
            )
            self.assertIn("ERROR: git", log.getvalue())

    def test_integration_disk_exhaustion_fails_closed_without_retrying(self):
        import errno
        from unittest.mock import Mock

        check = Mock(side_effect=OSError(errno.ENOSPC, "No space left on device"))
        with patch("sys.stdout", new_callable=io.StringIO) as log:
            self.assertEqual(preflight.integration_step(check, Path("."), {}), 2)
        check.assert_called_once()
        self.assertIn("No space left on device", log.getvalue())
        self.assertIn("free disk space/inodes", log.getvalue())
        self.assertNotIn("PASSED", log.getvalue())

    @unittest.skipIf(preflight.os.name == "nt", "POSIX watchdog fixture")
    def test_integration_watchdog_propagates_failures(self):
        import os
        import subprocess

        script = Path(__file__).resolve().parents[1] / ".factory/validate.sh"
        with tempfile.TemporaryDirectory() as raw:
            watchdog = Path(raw) / "gtimeout"
            for code, expected in [
                (0, 0),
                (1, 1),
                (2, 2),
                (124, 124),
                (137, 124),
                (125, 2),
                (126, 2),
                (127, 2),
            ]:
                with self.subTest(code=code):
                    watchdog.write_text(f"#!/bin/bash\nexit {code}\n")
                    watchdog.chmod(0o755)
                    result = subprocess.run(
                        ["bash", str(script)],
                        capture_output=True,
                        env=dict(os.environ, PATH=raw + os.pathsep + os.environ["PATH"]),
                    )
                    self.assertEqual(result.returncode, expected, result.stderr)

    def test_quick_timeout_kills_worker_and_children(self):
        from unittest.mock import Mock

        process = Mock(pid=123)
        process.wait.side_effect = [preflight.subprocess.TimeoutExpired([], 9), 0]
        kill_signal = 9
        with (
            patch.object(preflight.os, "name", "posix"),
            patch.object(preflight.subprocess, "Popen", return_value=process),
            patch.object(preflight.os, "killpg", create=True) as kill,
            patch.object(preflight.signal, "SIGKILL", kill_signal, create=True),
            patch("sys.stdout", new_callable=io.StringIO),
        ):
            self.assertEqual(preflight.bounded_quick(["--commit", "HEAD"]), 124)
        kill.assert_called_once_with(123, kill_signal)
        self.assertEqual(process.wait.call_args_list[0].kwargs["timeout"], 9)

    def test_quick_windows_timeout_kills_worker_and_children(self):
        from unittest.mock import Mock

        process = Mock(pid=123)
        process.wait.side_effect = [preflight.subprocess.TimeoutExpired([], 9), 0]
        with (
            patch.object(preflight.os, "name", "nt"),
            patch.object(preflight.subprocess, "Popen", return_value=process),
            patch.object(preflight.subprocess, "run") as kill,
            patch("sys.stdout", new_callable=io.StringIO),
        ):
            self.assertEqual(preflight.bounded_quick([]), 124)
        kill.assert_called_once_with(
            ["taskkill", "/F", "/T", "/PID", "123"],
            stdout=preflight.subprocess.DEVNULL,
            stderr=preflight.subprocess.DEVNULL,
        )
        self.assertEqual(process.wait.call_args_list[0].kwargs["timeout"], 9)
        self.assertEqual(process.wait.call_count, 2)

    def test_quick_plan_has_no_build_tests_or_network(self):
        with (
            quick_source() as root,
            patch.object(
                preflight.subprocess,
                "run",
                return_value=preflight.subprocess.CompletedProcess([], 0),
            ) as run,
            patch("sys.stdout", new_callable=io.StringIO),
        ):
            self.assertEqual(preflight.run_quick(root, {}), 0)
        commands = [call.args[0] for call in run.call_args_list]
        cargo = next(cmd for cmd in commands if cmd[0] == "cargo")
        self.assertIn("--offline", cargo)
        self.assertEqual(cargo[1], "metadata")
        self.assertFalse(any(cmd[0] in ("./gradlew", "javac", "rustc") for cmd in commands))
        self.assertFalse(
            any(cmd[:2] in (["cargo", "test"], ["cargo", "build"]) for cmd in commands)
        )

    def test_quick_checks_overlap_and_preserve_every_command(self):
        import threading

        # A sequential implementation breaks the barrier rather than relying
        # on machine-dependent sleeps or elapsed-time assertions.
        commands = []
        barrier = threading.Barrier(len(preflight.source_checks()) + 2, timeout=3)
        lock = threading.Lock()

        def run(command, **kwargs):
            with lock:
                commands.append(command)
            barrier.wait()
            return preflight.subprocess.CompletedProcess(command, 0)

        with (
            quick_source() as root,
            patch.object(preflight.subprocess, "run", side_effect=run),
            patch("sys.stdout", new_callable=io.StringIO),
        ):
            self.assertEqual(preflight.run_quick(root, {}), 0)
        self.assertEqual(len(commands), len(preflight.source_checks()) + 2)
        self.assertEqual(sum(cmd[0] == "rustfmt" for cmd in commands), 1)
        for command in preflight.source_checks():
            self.assertIn(preflight.source_command(command, root), commands)
        self.assertIn(
            ["cargo", "metadata", "--offline", "--locked", "--no-deps", "--format-version", "1"],
            commands,
        )

    def test_every_quick_command_uses_the_native_tool_working_directory(self):
        with (
            quick_source() as root,
            patch.object(preflight, "command_directory", return_value="native-cwd") as cwd,
            patch.object(
                preflight.subprocess,
                "run",
                return_value=preflight.subprocess.CompletedProcess([], 0),
            ) as run,
            patch("sys.stdout", new_callable=io.StringIO),
        ):
            self.assertEqual(preflight.run_quick(root, {}), 0)
        self.assertTrue(cwd.call_args_list)
        for call in cwd.call_args_list:
            self.assertEqual(call.args, (root,))
        self.assertEqual(run.call_count, len(preflight.source_checks()) + 2)
        for call in run.call_args_list:
            self.assertEqual(call.kwargs["cwd"], "native-cwd")
            self.assertEqual(call.kwargs["stdin"], preflight.subprocess.DEVNULL)

    def test_quick_source_without_rust_still_runs_every_other_check(self):
        with (
            quick_source(rust_files=()) as root,
            patch.object(
                preflight.subprocess,
                "run",
                return_value=preflight.subprocess.CompletedProcess([], 0),
            ) as run,
            patch("sys.stdout", new_callable=io.StringIO),
        ):
            self.assertEqual(preflight.run_quick(root, {}), 0)
        commands = [call.args[0] for call in run.call_args_list]
        self.assertEqual(len(commands), len(preflight.source_checks()) + 1)
        self.assertFalse(any(command[0] == "rustfmt" for command in commands))
        for command in preflight.source_checks():
            self.assertIn(preflight.source_command(command, root), commands)
        self.assertIn(
            ["cargo", "metadata", "--offline", "--locked", "--no-deps", "--format-version", "1"],
            commands,
        )

    def test_quick_failure_or_missing_tool_never_skips_another_check(self):
        command_count = len(preflight.source_checks()) + 2
        for failed_index in range(command_count):
            for missing in (False, True):
                with self.subTest(failed_index=failed_index, missing=missing):
                    results = [
                        preflight.subprocess.CompletedProcess([], 0) for _ in range(command_count)
                    ]
                    results[failed_index] = (
                        FileNotFoundError("missing tool")
                        if missing
                        else preflight.subprocess.CompletedProcess([], 7, stderr="failure\n")
                    )
                    with (
                        quick_source() as root,
                        patch.object(preflight.subprocess, "run", side_effect=results) as run,
                        patch("sys.stdout", new_callable=io.StringIO) as log,
                    ):
                        self.assertEqual(preflight.run_quick(root, {}), 1 if missing else 7)
                    self.assertEqual(run.call_count, command_count)
                    self.assertIn("QUICK CHECK FAILED:", log.getvalue())
                    self.assertIn("missing tool" if missing else "failure", log.getvalue())
                    self.assertNotIn("QUICK CHECK PASSED", log.getvalue())

    def test_quick_rust_batches_parse_every_file_once_and_propagate_failure(self):
        names = [f"source{index}.rs" for index in range(13)]
        parsed = []
        commands = []

        def run(command, **kwargs):
            commands.append(command)
            code = 0
            if command[0] == "rustfmt":
                self.assertEqual(
                    command[:7],
                    [
                        "rustfmt",
                        "--edition",
                        "2021",
                        "--emit",
                        "stdout",
                        "--config",
                        "skip_children=true",
                    ],
                )
                parsed.extend(command[7:])
                code = 42 if "source7.rs" in command else 0
            return preflight.subprocess.CompletedProcess(command, code)

        with quick_source(names) as root:
            with (
                patch.object(preflight.subprocess, "run", side_effect=run),
                patch("sys.stdout", new_callable=io.StringIO) as log,
            ):
                self.assertEqual(preflight.run_quick(root, {}), 42)
        self.assertCountEqual(parsed, names)
        self.assertEqual(sum(cmd[0] == "rustfmt" for cmd in commands), 4)
        self.assertEqual(len(commands), len(preflight.source_checks()) + 5)
        self.assertNotIn("QUICK CHECK PASSED", log.getvalue())

    def test_all_targets_are_compiled_and_gui_tests_are_not_name_filtered(self):
        commands = [command for _, command in preflight.checks(["native"], "native-target")]
        self.assertIn(
            [
                "cargo",
                "check",
                "--locked",
                "--workspace",
                "--all-targets",
                "--target",
                "native-target",
            ],
            commands,
        )
        gui = next(command for command in commands if "factory-gui" in command)
        self.assertEqual(gui[1], "test")
        self.assertIn("--all-targets", gui)
        self.assertNotIn("--skip", gui)

    def test_legacy_postgres_fixtures_are_excluded_from_the_shared_partition(self):
        commands = [command for _, command in preflight.checks(["native"])]
        runner = next(command for command in commands if "factory-runner" in command)
        self.assertEqual(runner.count("--skip"), 2)
        for name in preflight.POSTGRES_RUNNER_TESTS:
            self.assertIn(name, runner)
        server = next(command for command in commands if "factoryd" in command)
        self.assertEqual(server[-1], "stateless_")
        self.assertNotIn("with-test-postgres.py", str(commands))

    def test_native_partition_checks_configuration_isolation_without_starting_services(self):
        commands = [command for _, command in preflight.checks(["native"])]
        self.assertIn(
            ["node", "--test", "crates/factory-opencode/runtime/scope.test.mjs"], commands
        )
        self.assertIn(
            ["cargo", "test", "--locked", "-p", "factoryd", "--bin", "factoryd"],
            commands,
        )
        self.assertIn(
            [
                "node",
                "--test",
                "crates/factory-opencode/runtime/statistics-capture.test.mjs",
                "crates/factory-opencode/tests/statistics_runtime.test.mjs",
                "crates/factory-opencode/tests/interaction_tools_runtime.test.mjs",
            ],
            commands,
        )
        self.assertIn(
            ["node", "--test", "crates/factory-opencode/runtime/event-publication.test.mjs"],
            commands,
        )

    def test_native_partition_covers_stateless_release_delivery_and_all_binary_modules(self):
        for target in [None, "native-target"]:
            commands = [command for _, command in preflight.checks(["native"], target)]
            target_args = ["--target", target] if target else []
            server = ["cargo", "test", "--locked", *target_args, "-p", "factoryd"]
            self.assertIn([*server, "--lib", "stateless_"], commands)
            self.assertEqual(
                [cmd for cmd in commands if cmd[: len(server) + 1] == [*server, "--bin"]],
                [[*server, "--bin", "factoryd"]],
            )

    def test_ci_cannot_add_a_second_native_test_plan_or_start_a_test_database(self):
        workflows = Path(__file__).resolve().parents[1] / ".github/workflows"
        native = (workflows / "build.yml").read_text()
        self.assertIn('python scripts/preflight.py --scope native --target "$BUILD_TARGET"', native)
        for path in workflows.glob("*.yml"):
            text = path.read_text()
            self.assertIsNone(
                re.search(r"\bcargo(?:\s+\+\S+)?\s+test\b", text),
                f"{path.name}: use the shared preflight",
            )
            for forbidden in (
                "with-test-postgres",
                "TEST_DATABASE_URL",
                "initdb",
                "pg_ctl",
                "image: postgres",
                "postgresql://",
            ):
                self.assertNotIn(forbidden, text, f"{path.name}: use the shared preflight")
