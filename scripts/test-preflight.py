#!/usr/bin/env python3
"""Offline tests of the preflight policy and push gate; no builds or services."""

import importlib.util
import io
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import preflight
from preflight_plan_tests import PreflightPlanTests


class PreflightTests(PreflightPlanTests, unittest.TestCase):
    def test_quick_watchdog_allows_cold_runner_checks_and_preserves_the_result(self):
        for result in (0, 1, 2):
            process = Mock()
            process.wait.return_value = result
            with (
                self.subTest(result=result),
                patch.object(preflight.subprocess, "Popen", return_value=process) as start,
            ):
                self.assertEqual(preflight.bounded_quick(["--commit", "fixture"]), result)
            process.wait.assert_called_once_with(timeout=60)
            self.assertEqual(
                start.call_args.args[0],
                [
                    preflight.sys.executable,
                    str(preflight.PREFLIGHT),
                    "--quick-worker",
                    "--commit",
                    "fixture",
                ],
            )

    def test_quick_watchdog_still_terminates_and_reaps_timed_out_workers(self):
        for windows in (False, True):
            process = Mock(pid=1234)
            process.wait.side_effect = [
                preflight.subprocess.TimeoutExpired("fixture", 60),
                1,
            ]
            with (
                self.subTest(windows=windows),
                patch.object(preflight.os, "name", "nt" if windows else "posix"),
                patch.object(preflight.subprocess, "Popen", return_value=process),
                patch.object(preflight.subprocess, "run") as terminate_tree,
                patch.object(preflight.os, "killpg", create=True) as kill_group,
                patch.object(preflight.signal, "SIGKILL", 9, create=True),
                patch("sys.stdout", new_callable=io.StringIO) as log,
            ):
                self.assertEqual(preflight.bounded_quick([]), 124)
                self.assertEqual(process.wait.call_count, 2)
                self.assertEqual(process.wait.call_args_list[-1].args, ())
                self.assertIn("exceeded 60s", log.getvalue())
                if windows:
                    self.assertEqual(
                        terminate_tree.call_args.args[0],
                        ["taskkill", "/F", "/T", "/PID", "1234"],
                    )
                    kill_group.assert_not_called()
                else:
                    kill_group.assert_called_once_with(1234, preflight.signal.SIGKILL)
                    terminate_tree.assert_not_called()

    def test_desktop_fixtures_use_wsl_and_the_native_windows_worker(self):
        source = Path("checkout with spaces")
        command = preflight.source_command(
            [preflight.sys.executable, "scripts/test-release-desktop.py"], source, windows=True
        )
        self.assertEqual(command[0], "wsl.exe")
        self.assertEqual(command[-1], "scripts/test-release-desktop.py")
        with patch.object(preflight.os, "name", "nt"):
            commands = [command for _, command in preflight.checks(["source"])]
        self.assertIn(
            [
                "powershell.exe",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                "scripts/test-release-windows-close.ps1",
            ],
            commands,
        )
        self.assertIn(
            [
                "powershell.exe",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                "scripts/test-release-windows.ps1",
            ],
            commands,
        )
        self.assertIn(
            [
                "powershell.exe",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                "scripts/test-gui-windows-paths.ps1",
            ],
            commands,
        )

    def test_posix_source_fixtures_use_wsl_with_separate_arguments(self):
        source = Path("checkout with spaces")
        for script in (
            "scripts/test-cleanup-deployment-cache.py",
            "scripts/test-play-release.py",
            "scripts/test-push-github-release.py",
            "scripts/test-release-runner-local.py",
            "scripts/test-release-native.py",
            "scripts/test-android-signing.py",
        ):
            command = [preflight.sys.executable, script]
            with self.subTest(script=script):
                result = preflight.source_command(command, source, windows=True)
                self.assertEqual(
                    result,
                    [
                        "wsl.exe",
                        "--cd",
                        preflight.command_directory(source),
                        "--exec",
                        "env",
                        "-u",
                        "TMPDIR",
                        "-u",
                        "TMP",
                        "-u",
                        "TEMP",
                        "PYTHONUTF8=1",
                        "PYTHONDONTWRITEBYTECODE=1",
                        "python3",
                        script,
                    ],
                )
                self.assertNotEqual(
                    preflight.source_command(command, source, windows=False)[0], "wsl.exe"
                )

    @unittest.skipUnless(preflight.os.name == "nt", "Win32 filesystem path boundary")
    def test_python_checks_and_discovery_read_long_checkout_paths(self):
        import subprocess

        with tempfile.TemporaryDirectory(dir=preflight.io_path(tempfile.gettempdir())) as raw:
            root = Path(raw)
            checks = root / ("checks-" * 35)
            checks.mkdir(parents=True)
            (root / "expected.txt").write_text("long checkout data", encoding="utf-8")
            (checks / "probe.py").write_text(
                "from pathlib import Path\n"
                "print((Path(__file__).resolve().parents[1] / 'expected.txt').read_text(encoding='utf-8'))\n",
                encoding="utf-8",
            )
            (checks / "test_probe.py").write_text(
                "from pathlib import Path\nimport unittest\n"
                "class Probe(unittest.TestCase):\n"
                "    def test_read(self):\n"
                "        self.assertEqual((Path(__file__).resolve().parents[1] / 'expected.txt')"
                ".read_text(encoding='utf-8'), 'long checkout data')\n",
                encoding="utf-8",
            )
            self.assertGreater(len(str(checks)), 260)
            for command in [
                [preflight.sys.executable, f"{checks.name}/probe.py"],
                [
                    preflight.sys.executable,
                    "-m",
                    "unittest",
                    "discover",
                    "-s",
                    checks.name,
                    "-p",
                    "test_*.py",
                ],
            ]:
                result = subprocess.run(
                    preflight.source_command(command, root),
                    cwd=preflight.source_directory(command, root),
                    capture_output=True,
                    text=True,
                )
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertIn(
                    "long checkout data" if command[1].endswith(".py") else "Ran 1 test",
                    result.stdout + result.stderr,
                )

    def test_windows_python_paths_preserve_verbatim_drive_unc_and_device_paths(self):
        for path, expected in [
            (r"C:\checkout\scripts\check.py", r"\\?\C:\checkout\scripts\check.py"),
            (r"\\server\share\check.py", r"\\?\UNC\server\share\check.py"),
            (r"\\?\C:\checkout\check.py", r"\\?\C:\checkout\check.py"),
            (r"\\.\device", r"\\.\device"),
        ]:
            self.assertEqual(preflight.io_path(path, windows=True), expected)
        self.assertEqual(preflight.io_path("/tmp/checkout", windows=False), "/tmp/checkout")

    def test_windows_python_entrypoints_and_discovery_use_explicit_io_paths(self):
        root = Path("C:/checkout")
        with patch.object(preflight.os, "name", "nt"):
            script = preflight.source_command(["python.exe", "scripts/check.py", "--check"], root)
            discovery = preflight.source_command(
                [
                    "python.exe",
                    "-m",
                    "unittest",
                    "discover",
                    "-s",
                    "android/tools",
                    "-p",
                    "test_*.py",
                ],
                root,
            )
            self.assertEqual(script[1], preflight.io_path(root / "scripts/check.py", windows=True))
            self.assertEqual(discovery[5], preflight.io_path(root / "android/tools", windows=True))
            self.assertEqual(discovery[-1], "test_*.py")
            native = ["rustfmt", "--emit", "stdout", "src/main.rs"]
            self.assertEqual(preflight.source_command(native, root), native)

    def test_release_product_classification_requires_concrete_test_assertions(self):
        classify = preflight.product_test_failure
        self.assertTrue(
            classify(
                ["cargo", "test"],
                ["assertion `left == right` failed\n", "test result: FAILED. 1 failed\n"],
            )
        )
        self.assertTrue(
            classify(["/usr/bin/python3", "scripts/test-preflight.py"], ["FAILED (failures=1)\n"])
        )
        self.assertTrue(classify(["node", "--test"], ["ERR_ASSERTION\n# fail 1\n"]))
        for text in [
            "connection timed out",
            "401 authentication failed",
            "No space left on device",
            "could not download dependency",
            "test result: FAILED. 1 failed",
            "assertion failed",
            "FAILED (errors=1)",
        ]:
            self.assertFalse(classify(["cargo", "test"], [text]))
        self.assertFalse(
            classify(["cargo", "build"], ["assertion failed\ntest result: FAILED. 1 failed\n"])
        )

    def test_release_receipt_only_updates_a_runner_supplied_existing_file(self):
        with tempfile.TemporaryDirectory() as raw:
            path = Path(raw) / "failure"
            preflight.report_product_failure({})
            preflight.report_product_failure({"FACTORY_RELEASE_FAILURE_FILE": "relative"})
            self.assertFalse(path.exists())
            with self.assertRaises(FileNotFoundError):
                preflight.report_product_failure({"FACTORY_RELEASE_FAILURE_FILE": str(path)})
            path.write_text("infrastructure\n")
            preflight.report_product_failure({"FACTORY_RELEASE_FAILURE_FILE": str(path)})
            self.assertEqual(path.read_text(), "product\n")

    def test_failure_excerpt_retains_early_panics_and_bounds_large_diagnostics(self):
        lines = ["test earlier ... ok\n"] * 100
        lines += [
            "thread 'domain::case' panicked at src/domain.rs:42:9:\n",
            "assertion `left == right` failed\n",
            "  left: 1\n",
            " right: 2\n",
        ]
        lines += ["test later ... ok\n"] * 1000
        lines += ["test result: FAILED. 1 failed\n"]
        excerpt = preflight.failure_excerpt(lines)
        self.assertIn("src/domain.rs:42:9", excerpt)
        self.assertIn("left: 1", excerpt)
        self.assertIn("test result: FAILED", excerpt)
        self.assertLess(len(excerpt), 2000)
        huge = preflight.failure_excerpt(["error: " + "x" * 20000 + "\n"])
        self.assertLess(len(huge), 12100)
        self.assertIn("truncated", huge)

    def test_gate_summary_preserves_failure_after_later_success_without_retries(self):
        from unittest.mock import Mock

        failed = ["cargo", "test", "--no-fail-fast"]
        passed = ["fixture", "android"]
        process1 = Mock(
            stdout=io.StringIO(
                "thread 'case' panicked at src/case.rs:12:\nexpected receipt\n"
                "test result: FAILED. 1 failed\n"
            )
        )
        process1.wait.return_value = 101
        process2 = Mock(stdout=io.StringIO("BUILD SUCCESSFUL\n"))
        process2.wait.return_value = 0
        with (
            patch.object(preflight, "checks", return_value=[(False, failed), (True, passed)]),
            patch.object(preflight.subprocess, "Popen", side_effect=[process1, process2]) as run,
            patch("sys.stdout", new_callable=io.StringIO) as log,
        ):
            self.assertEqual(preflight.run_checks(Path("."), ["native", "android"], None, {}), 1)
        self.assertEqual(run.call_count, 2)
        summary = log.getvalue().split("PREFLIGHT FAILED:")[1]
        self.assertIn("cargo test --no-fail-fast", summary)
        self.assertIn("exit status: 101", summary)
        self.assertIn("src/case.rs:12", summary)
        self.assertIn("expected receipt", summary)
        self.assertNotIn("fixture android", summary)

    def test_gate_summary_handles_success_empty_rust_tests_and_startup_errors(self):
        from unittest.mock import Mock

        for code, output, expected in [
            (0, "test result: ok. 1 passed; 0 failed;\n", 0),
            (0, "test result: ok. 0 passed; 0 failed;\n", 1),
            (1, "linker failed\n", 1),
        ]:
            process = Mock(stdout=io.StringIO(output))
            process.wait.return_value = code
            with (
                self.subTest(code=code, output=output),
                patch.object(preflight, "checks", return_value=[(False, ["cargo", "test"])]),
                patch.object(preflight.subprocess, "Popen", return_value=process),
                patch("sys.stdout", new_callable=io.StringIO) as log,
            ):
                self.assertEqual(preflight.run_checks(Path("."), ["native"], None, {}), expected)
                self.assertEqual("PREFLIGHT FAILED:" in log.getvalue(), bool(expected))
                if expected and code == 0:
                    self.assertIn(
                        "no Rust tests passed", log.getvalue().split("PREFLIGHT FAILED:")[1]
                    )
        with (
            patch.object(preflight, "checks", return_value=[(False, ["absent"])]),
            patch.object(preflight.subprocess, "Popen", side_effect=FileNotFoundError("absent")),
            patch("sys.stdout", new_callable=io.StringIO) as log,
        ):
            self.assertEqual(preflight.run_checks(Path("."), ["native"], None, {}), 1)
        self.assertIn("absent", log.getvalue().split("PREFLIGHT FAILED:")[1])

    def test_shell_entrypoints_stay_lf_with_windows_checkout_settings(self):
        import subprocess

        root = Path(__file__).resolve().parents[1]
        env = preflight.check_environment()
        with tempfile.TemporaryDirectory() as raw:
            checkout = Path(raw)

            def git(*args):
                return subprocess.check_output(
                    ["git", "-c", "core.autocrlf=true", "-c", "core.safecrlf=false", *args],
                    cwd=checkout,
                    env=env,
                    stderr=subprocess.STDOUT,
                )

            git("init", "--quiet")
            scripts = (
                ".factory/validate.sh",
                ".factory/release.sh",
                "scripts/fixture.sh",
                ".githooks/pre-push",
            )
            for name in (".gitattributes", *scripts):
                path = checkout / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(
                    (root / name).read_bytes()
                    if name != "scripts/fixture.sh"
                    else b"#!/usr/bin/env bash\nset -euo pipefail\n"
                )
            (checkout / "control.txt").write_bytes(b"checkout conversion\n")
            git("add", ".")
            for name in (*scripts, "control.txt"):
                (checkout / name).unlink()
            git("checkout-index", "--all", "--force")
            self.assertIn(b"\r\n", (checkout / "control.txt").read_bytes())
            for name in scripts:
                with self.subTest(script=name):
                    self.assertNotIn(b"\r", (checkout / name).read_bytes())
                    result = subprocess.run(
                        ["bash", "-n", name], cwd=checkout, env=env, capture_output=True
                    )
                    self.assertEqual(result.returncode, 0, result.stderr)
            for key in ("FACTORY_RELEASE_ID", "FACTORY_RELEASE_RUNNER_ID"):
                env.pop(key, None)
            result = subprocess.run(
                ["bash", ".factory/release.sh"], cwd=checkout, env=env, capture_output=True
            )
            self.assertEqual(result.returncode, 1, result.stderr)
            self.assertIn(b"Dieses Skript", result.stderr)

    def test_windows_output_preserves_unicode_diagnostics(self):
        data = io.BytesIO()
        stream = io.TextIOWrapper(data, encoding="cp1252", newline="\n")
        with patch("sys.stdout", stream), patch("sys.stderr", io.StringIO()):
            preflight.configure_output()
            print("Projekt 界 – Überlege …", flush=True)
        self.assertEqual(data.getvalue().decode("utf-8"), "Projekt 界 – Überlege …\n")

    def test_android_preflight_checks_the_release_signing_configuration(self):
        self.assertIn(
            (False, [preflight.sys.executable, "scripts/check-android-signing.py"]),
            preflight.checks(["android"]),
        )

    def test_signing_check_uses_only_fixture_values_and_does_not_create_keys(self):
        spec = importlib.util.spec_from_file_location(
            "android_signing_check", Path(__file__).with_name("check-android-signing.py")
        )
        signing = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(signing)

        def configured(command, *, cwd, env, check):
            self.assertIn("help", command)
            self.assertIn("fail", command)
            self.assertNotIn(":app:assembleRelease", command)
            fixture = Path(env["YOLOFORGE_ANDROID_KEYSTORE"])
            self.assertFalse(fixture.exists())
            cache = Path(command[command.index("--project-cache-dir") + 1])
            self.assertEqual(cache.parent, fixture.parent)
            self.assertEqual(cache.parent.parent, Path(scratch))
            self.assertNotIn(cwd, cache.parents)
            for name in ("STORE_PASSWORD", "KEY_ALIAS", "KEY_PASSWORD"):
                self.assertEqual(env["YOLOFORGE_ANDROID_" + name], "fixture")
            return type("Result", (), {"returncode": 0})()

        with (
            tempfile.TemporaryDirectory() as scratch,
            patch.dict(signing.os.environ, {"TMPDIR": scratch}),
            patch.object(signing.subprocess, "run", side_effect=configured),
        ):
            self.assertEqual(signing.check(), 0)
            self.assertEqual(list(Path(scratch).iterdir()), [])

    def test_release_proof_requires_full_gate_success(self):
        spec = importlib.util.spec_from_file_location(
            "release_check", Path(__file__).with_name("release-check.py")
        )
        release = importlib.util.module_from_spec(spec)
        with patch.dict("sys.modules", {"preflight": preflight}):
            spec.loader.exec_module(release)
        with tempfile.TemporaryDirectory() as raw:
            proof = Path(raw) / "yoloforge-release-check.json"
            for status in (0, 1, 2):
                proof.write_text('{"complete": true}')
                with (
                    self.subTest(status=status),
                    patch.object(release, "git", side_effect=["a" * 40, raw]),
                    patch.object(preflight, "check_commit", return_value=status) as check,
                    patch("sys.argv", ["release-check.py", "--commit", "a" * 40]),
                    patch("sys.stdout", new_callable=io.StringIO),
                ):
                    if status:
                        with self.assertRaises(SystemExit) as error:
                            release.main()
                        self.assertEqual(error.exception.code, status)
                        self.assertFalse(proof.exists())
                    else:
                        release.main()
                        self.assertEqual(
                            preflight.json.loads(proof.read_text()),
                            {
                                "commit": "a" * 40,
                                "policy": release.POLICY,
                                "complete": True,
                                "scopes": list(preflight.SCOPES),
                            },
                        )
                    self.assertEqual(check.call_args.args[1], preflight.SCOPES)
                    self.assertTrue(check.call_args.kwargs["release_build"])

    def test_database_credentials_are_removed(self):
        with patch.dict(
            preflight.os.environ,
            {
                "TEST_DATABASE_URL": "production",
                "DATABASE_URL": "production",
                "PGSERVICE": "production",
                "FACTORY_TEST_DATABASE_URL": "production",
                "FACTORY_TEST_POSTGRES_URL": "production",
                "PGHOST": "production",
                "PGPORT": "5432",
                "PGDATABASE": "production",
                "PGUSER": "production",
                "PGPASSWORD": "production",
                "PGSERVICEFILE": "/user/database.conf",
                "PATH": "/tools",
                "PYTHONUTF8": "0",
                "GIT_DIR": "/user/repository/.git",
                "GIT_INDEX_FILE": "/user/index",
                "GIT_WORK_TREE": "/user/repository",
                "GIT_COMMON_DIR": "/user/repository/.git",
                "GIT_OBJECT_DIRECTORY": "/user/repository/.git/objects",
                "GIT_ALTERNATE_OBJECT_DIRECTORIES": "/other/objects",
            },
            clear=True,
        ):
            self.assertEqual(preflight.check_environment(), {"PATH": "/tools", "PYTHONUTF8": "1"})

    def test_native_release_receipt_does_not_authorize_android(self):
        spec = importlib.util.spec_from_file_location(
            "release_check", Path(__file__).with_name("release-check.py")
        )
        release = importlib.util.module_from_spec(spec)
        with patch.dict("sys.modules", {"preflight": preflight}):
            spec.loader.exec_module(release)
        with tempfile.TemporaryDirectory() as raw:
            proof = Path(raw) / "yoloforge-release-check.json"
            proof.write_text(
                preflight.json.dumps(
                    {
                        "commit": "a" * 40,
                        "policy": release.POLICY,
                        "complete": True,
                        "scopes": ["source", "native"],
                    }
                )
            )
            for args, accepted in [
                (["--scope", "source", "--scope", "native"], True),
                (["--scope", "android"], False),
                ([], False),
            ]:
                with (
                    self.subTest(args=args),
                    patch.object(release, "git", side_effect=["a" * 40, raw]),
                    patch("sys.argv", ["release-check.py", "--require", *args]),
                    patch("sys.stdout", new_callable=io.StringIO),
                ):
                    if accepted:
                        release.main()
                    else:
                        with self.assertRaises(SystemExit):
                            release.main()

    def test_windows_native_tool_cwd_drops_only_the_extended_path_prefix(self):
        cases = [
            (r"\\?\C:\runner\assigned worktree", r"C:\runner\assigned worktree"),
            (r"\\?\UNC\server\share\worktree", r"\\server\share\worktree"),
            (r"C:\runner\worktree", r"C:\runner\worktree"),
            (r"\\server\share\worktree", r"\\server\share\worktree"),
        ]
        for original, expected in cases:
            with self.subTest(path=original), patch.object(preflight.os, "name", "nt"):
                self.assertEqual(preflight.command_directory(original), expected)
        with patch.object(preflight.os, "name", "posix"):
            self.assertEqual(preflight.command_directory(r"\\?\literal"), r"\\?\literal")

    def test_windows_quick_rustfmt_keeps_all_inputs_within_the_command_line_limit(self):
        paths = [f"crates/a long directory/{'detail-' * 20}{index}.rs" for index in range(1200)]
        with patch.object(preflight.os, "name", "nt"):
            commands = list(preflight.quick_rustfmt_commands(paths))
        self.assertCountEqual(
            paths, [path for command in commands for path in command if path.endswith(".rs")]
        )
        self.assertGreater(len(commands), 4)
        for command in commands:
            length = len(preflight.subprocess.list2cmdline(command).encode("utf-16-le")) // 2
            self.assertLess(length, 32_767)

    def test_windows_python_sources_keep_extended_paths_and_discovery_patterns(self):
        python = preflight.sys.executable
        root = r"C:\runner\deep worktree"
        script = [python, "scripts/check.py", "--check"]
        discovery = [python, "-m", "unittest", "discover", "-s", "android/tools", "-p", "test_*.py"]
        with patch.object(preflight.os, "name", "nt"):
            self.assertEqual(
                preflight.source_command(script, root),
                [python, r"\\?\C:\runner\deep worktree\scripts\check.py", "--check"],
            )
            self.assertEqual(
                preflight.source_command(discovery, root),
                [
                    python,
                    "-m",
                    "unittest",
                    "discover",
                    "-s",
                    r"\\?\C:\runner\deep worktree\android\tools",
                    "-p",
                    "test_*.py",
                ],
            )
            long_discovery = [*discovery[:4], "--start-directory", *discovery[5:]]
            self.assertEqual(
                preflight.source_command(long_discovery, root)[5],
                r"\\?\C:\runner\deep worktree\android\tools",
            )
            for source in [r"\\server\share\worktree", r"\\?\UNC\server\share\worktree"]:
                self.assertEqual(
                    preflight.source_command(script, source)[1],
                    r"\\?\UNC\server\share\worktree\scripts\check.py",
                )
            self.assertEqual(
                preflight.source_command(["rustfmt", "source.rs"], root), ["rustfmt", "source.rs"]
            )
            self.assertEqual(preflight.source_directory(script, root), root)
            long_root = root + "\\nested" * 40
            self.assertEqual(preflight.source_directory(script, long_root), "\\\\?\\" + long_root)
            self.assertEqual(preflight.source_directory(["rustfmt"], root), root)
        with patch.object(preflight.os, "name", "posix"):
            self.assertEqual(preflight.source_command(script, root), script)
        self.assertEqual(script, [python, "scripts/check.py", "--check"])

    def test_push_checks_outgoing_tips_not_head_and_ignores_deletions(self):
        a, b = "a" * 40, "b" * 40
        rows = [
            f"refs/heads/main {a} refs/heads/main {b}\n",
            f"refs/tags/checkpoint {a} refs/tags/checkpoint {'0' * 40}\n",
            f"(delete) {'0' * 40} refs/heads/old {b}\n",
        ]
        with patch.object(preflight, "git", return_value=b) as git:
            self.assertEqual(preflight.push_commits(rows), [b])
            self.assertTrue(all(call.args[-1] == a + "^{commit}" for call in git.call_args_list))

    def test_push_rejects_tag_version_mismatch_before_publication(self):
        manifest = '[workspace.package]\nversion = "0.2.70"\n'
        with patch.object(preflight, "git", side_effect=["a" * 40, manifest]):
            with self.assertRaisesRegex(ValueError, "expected refs/tags/v0.2.70"):
                preflight.push_commits(
                    [f"refs/tags/v0.2.69 {'a' * 40} refs/tags/v0.2.69 {'0' * 40}"]
                )

    def test_failure_does_not_skip_other_checks(self):
        with (
            patch.object(preflight, "checks", return_value=[(False, ["missing"])] * 2),
            patch.object(
                preflight.subprocess, "Popen", side_effect=FileNotFoundError("missing")
            ) as run,
            patch("sys.stdout", new_callable=io.StringIO),
        ):
            self.assertEqual(preflight.run_checks(Path("."), [], None, {}), 1)
            self.assertEqual(run.call_count, 2)

    def test_zero_matching_rust_tests_are_a_failure(self):
        from unittest.mock import Mock

        process = Mock(stdout=io.StringIO("test result: ok. 0 passed; 12 filtered out;\n"))
        process.wait.return_value = 0
        with (
            patch.object(preflight, "checks", return_value=[(False, ["cargo", "test"])]),
            patch.object(preflight.subprocess, "Popen", return_value=process),
            patch("sys.stdout", new_callable=io.StringIO),
        ):
            self.assertEqual(preflight.run_checks(Path("."), [], None, {}), 1)

    def test_ten_passing_tests_are_not_mistaken_for_zero(self):
        from unittest.mock import Mock

        process = Mock(stdout=io.StringIO("test result: ok. 10 passed; 0 failed;\n"))
        process.wait.return_value = 0
        with (
            patch.object(preflight, "checks", return_value=[(False, ["cargo", "test"])]),
            patch.object(preflight.subprocess, "Popen", return_value=process),
            patch("sys.stdout", new_callable=io.StringIO),
        ):
            self.assertEqual(preflight.run_checks(Path("."), [], None, {}), 0)

    def test_export_checks_exact_commit_and_uses_separate_source(self):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            import subprocess

            subprocess.run(["git", "init", "-q", str(root)], check=True)
            (root / "tracked").write_text("committed")
            subprocess.run(["git", "-C", str(root), "add", "tracked"], check=True)
            subprocess.run(
                [
                    "git",
                    "-C",
                    str(root),
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.com",
                    "commit",
                    "-qm",
                    "fixture",
                ],
                check=True,
            )
            (root / "tracked").write_text("uncommitted")
            scratch = root / "explicit scratch"
            scratch.mkdir()

            def verify(source, scopes, target, env):
                self.assertEqual((source / "tracked").read_text(), "committed")
                self.assertNotEqual(source, root)
                self.assertEqual(source.parent.parent, Path(preflight.io_path(scratch)))
                return 0

            def release(command, cwd, env):
                self.assertEqual(
                    command,
                    [
                        "cargo",
                        "build",
                        "--locked",
                        "--release",
                        "-p",
                        "factoryd",
                        "-p",
                        "factory-runner",
                        "-p",
                        "factory-gui",
                    ],
                )
                self.assertEqual((cwd / "tracked").read_text(), "committed")
                return subprocess.CompletedProcess(command, 0)

            real_run = subprocess.run

            def dispatch(command, *args, **kwargs):
                return (
                    release(command, **kwargs)
                    if command[0] == "cargo"
                    else real_run(command, *args, **kwargs)
                )

            with (
                patch.object(preflight, "ROOT", root),
                patch.object(preflight, "run_checks", side_effect=verify) as full_check,
                patch.object(preflight.subprocess, "run", side_effect=dispatch) as run,
                patch("sys.stdout", new_callable=io.StringIO),
            ):
                self.assertEqual(
                    preflight.check_commit(
                        "HEAD",
                        preflight.SCOPES,
                        None,
                        {"CARGO_TARGET_DIR": raw, "TMPDIR": str(scratch)},
                        release_build=True,
                    ),
                    0,
                )
                self.assertEqual(full_check.call_args.args[1], preflight.SCOPES)
                self.assertEqual(run.call_args.args[0], preflight.NATIVE_RELEASE_BUILD)
                self.assertEqual(list(scratch.iterdir()), [])

            # skipTests bypasses test execution, not export of the exact source
            # or the selected release build. It must not probe host Cargo either.
            with (
                patch.object(preflight, "ROOT", root),
                patch.object(preflight, "run_checks") as full_check,
                patch.object(preflight.subprocess, "run", side_effect=dispatch),
                patch("sys.stdout", new_callable=io.StringIO),
            ):
                self.assertEqual(
                    preflight.check_commit(
                        "HEAD", preflight.SCOPES, None, {}, release_build=True, skip_tests=True
                    ),
                    0,
                )
                full_check.assert_not_called()

    @unittest.skipIf(preflight.os.name == "nt", "POSIX hook executable fixture")
    def test_git_push_hook_prevents_publication_when_checks_fail(self):
        import subprocess

        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            repo, remote = root / "repo", root / "remote.git"
            subprocess.run(["git", "init", "-q", str(repo)], check=True)
            subprocess.run(["git", "init", "-q", "--bare", str(remote)], check=True)
            scripts = repo / "scripts"
            scripts.mkdir()
            # Test the real hook contract without starting the real build.
            (scripts / "preflight.py").write_text(
                "import sys\nassert sys.argv[1:] == ['--push']\n"
                "assert len(sys.stdin.read().split()) == 4\nsys.exit(1)\n"
            )
            hooks = repo / ".githooks"
            hooks.mkdir()
            hook = hooks / "pre-push"
            hook.write_bytes(
                (Path(__file__).resolve().parents[1] / ".githooks/pre-push").read_bytes()
            )
            hook.chmod(0o755)

            def git(*args, **kwargs):
                return subprocess.run(["git", "-C", str(repo), *args], **kwargs)

            git("add", ".", check=True)
            git(
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-qm",
                "fixture",
                check=True,
            )
            git("config", "core.hooksPath", ".githooks", check=True)
            result = git("push", str(remote), "HEAD:refs/heads/main", capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(
                subprocess.check_output(
                    ["git", "--git-dir", str(remote), "for-each-ref", "--format=%(refname)"]
                ),
                b"",
            )


if __name__ == "__main__":
    unittest.main()
