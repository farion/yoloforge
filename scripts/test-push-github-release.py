#!/usr/bin/env python3
"""Offline tests: no Git commands, network, services or release execution."""

import importlib.util
import io
from contextlib import redirect_stdout
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location(
    "push_github", ROOT / "scripts/push-github-release.py"
)
release = importlib.util.module_from_spec(spec)
spec.loader.exec_module(release)
COMMIT = "a" * 40
TAG_OBJECT = "b" * 40


class GitHubPushTests(unittest.TestCase):
    def test_prepare_fetches_remote_versions_and_merges_main_before_any_build(self):
        calls = []
        temporary = []

        def run(command, *, env, check, **kwargs):
            self.assertTrue(check)
            self.assertNotIn("FACTORY_INPUT_GITHUB_TOKEN", env)
            self.assertNotIn("FACTORY_INPUT_GITHUB_USERNAME", env)
            temporary.append(Path(env["YOLOFORGE_GITHUB_CREDENTIALS"]).parent)
            calls.append(command[5:])
            self.assertEqual(kwargs, {})
            return subprocess.CompletedProcess(command, 0)

        with (
            patch.dict(
                os.environ,
                {"FACTORY_INPUT_GITHUB_USERNAME": "user", "FACTORY_INPUT_GITHUB_TOKEN": "secret"},
                clear=True,
            ),
            patch.object(release.subprocess, "run", side_effect=run),
        ):
            release.prepare_release()
        self.assertEqual(
            calls,
            [
                ["fetch", "--no-tags", release.REPOSITORY, "refs/heads/main"],
                [
                    "fetch",
                    "--atomic",
                    "--prune",
                    "--no-tags",
                    "--no-write-fetch-head",
                    release.REPOSITORY,
                    "+refs/tags/*:refs/remotes/github-release/tags/*",
                ],
                ["merge", "--no-edit", "--no-stat", "FETCH_HEAD"],
            ],
        )
        self.assertTrue(all(not path.exists() for path in temporary))

    def test_prepare_stops_on_fetch_failure_or_merge_conflict(self):
        for failing_call in (1, 2, 3):
            calls = []
            temporary = []

            def run(command, *, env, check, **kwargs):
                calls.append(command)
                temporary.append(Path(env["YOLOFORGE_GITHUB_CREDENTIALS"]).parent)
                if len(calls) == failing_call:
                    raise subprocess.CalledProcessError(1, command)
                return subprocess.CompletedProcess(command, 0, stdout="")

            with (
                self.subTest(failing_call=failing_call),
                patch.dict(
                    os.environ,
                    {
                        "FACTORY_INPUT_GITHUB_USERNAME": "user",
                        "FACTORY_INPUT_GITHUB_TOKEN": "secret",
                    },
                    clear=True,
                ),
                patch.object(release.subprocess, "run", side_effect=run),
            ):
                with self.assertRaises(subprocess.CalledProcessError):
                    release.prepare_release()
            self.assertEqual(len(calls), failing_call)
            self.assertTrue(all(not path.exists() for path in temporary))

    def test_prepare_keeps_conflicting_historical_tags_out_of_local_tag_namespace(self):
        local_tags = {f"refs/tags/v0.2.{version}": COMMIT for version in (108, 109, 122, 129)}
        remote_tags = dict.fromkeys(local_tags, TAG_OBJECT)
        remote_tags["refs/tags/v0.2.170"] = TAG_OBJECT
        references = dict(local_tags)
        fetch_head = None
        merged = []

        def run(command, *, env, check):
            nonlocal fetch_head
            args = command[5:]
            if args[0] == "merge":
                self.assertEqual(args[-1], "FETCH_HEAD")
                merged.append(fetch_head)
            elif args[-1] == "refs/heads/main":
                self.assertIn("--no-tags", args)
                fetch_head = "c" * 40
            else:
                self.assertIn("--no-tags", args)
                self.assertIn("--no-write-fetch-head", args)
                self.assertIn("--atomic", args)
                self.assertIn("--prune", args)
                source, destination = args[-1].lstrip("+").split(":")
                self.assertEqual(source, "refs/tags/*")
                self.assertEqual(destination, "refs/remotes/github-release/tags/*")
                for name, oid in remote_tags.items():
                    target = destination[:-1] + name.removeprefix(source[:-1])
                    self.assertFalse(target.startswith("refs/tags/"))
                    references[target] = oid
            return subprocess.CompletedProcess(command, 0)

        with (
            patch.dict(
                os.environ,
                {"FACTORY_INPUT_GITHUB_USERNAME": "user", "FACTORY_INPUT_GITHUB_TOKEN": "secret"},
                clear=True,
            ),
            patch.object(release.subprocess, "run", side_effect=run),
        ):
            release.prepare_release()
        self.assertEqual(
            {name: oid for name, oid in references.items() if name.startswith("refs/tags/")},
            local_tags,
        )
        self.assertEqual(references["refs/remotes/github-release/tags/v0.2.170"], TAG_OBJECT)
        self.assertEqual(merged, ["c" * 40])

    def test_prepare_cli_uses_isolated_remote_snapshot_before_merging(self):
        # Exercise the entry point and real process arguments, but replace Git
        # with an inert executable. No repository, network or tag is touched.
        with tempfile.TemporaryDirectory(prefix="github-prepare-test-") as raw:
            root = Path(raw)
            executable = root / "git"
            executable.write_text(
                f"#!{sys.executable}\n"
                "import json, os, sys\n"
                "from pathlib import Path\n"
                "args = sys.argv[5:]\n"
                "with Path(os.environ['CALL_LOG']).open('a') as log:\n"
                "    log.write(json.dumps(args) + '\\n')\n"
                "if args[0] == 'fetch':\n"
                "    assert '--no-tags' in args\n"
                "    if args[-1] != 'refs/heads/main':\n"
                "        if args[-1] == 'refs/tags/*:refs/tags/*':\n"
                "            sys.exit('would clobber existing tag')\n"
                "        assert args[-1] == "
                "'+refs/tags/*:refs/remotes/github-release/tags/*'\n"
                "        assert {'--atomic', '--prune', '--no-write-fetch-head'} <= set(args)\n"
                "        sys.exit(int(os.environ['FETCH_EXIT']))\n"
                "else:\n"
                "    assert args == ['merge', '--no-edit', '--no-stat', 'FETCH_HEAD']\n"
            )
            executable.chmod(0o700)
            log = root / "calls.jsonl"
            environment = {
                "PATH": str(root),
                "TMPDIR": str(root),
                "CALL_LOG": str(log),
                "FACTORY_INPUT_GITHUB_USERNAME": "fixture-user",
                "FACTORY_INPUT_GITHUB_TOKEN": "fixture-token",
            }
            for exit_code in (0, 17):
                with self.subTest(fetch_exit=exit_code):
                    log.write_text("")
                    result = subprocess.run(
                        [
                            sys.executable,
                            "-B",
                            str(ROOT / "scripts/push-github-release.py"),
                            "--prepare",
                        ],
                        cwd=root,
                        env={**environment, "FETCH_EXIT": str(exit_code)},
                        capture_output=True,
                        text=True,
                        timeout=10,
                    )
                    calls = [json.loads(line) for line in log.read_text().splitlines()]
                    self.assertEqual(result.returncode, 0 if exit_code == 0 else 1, result.stderr)
                    self.assertEqual(
                        [call[0] for call in calls],
                        ["fetch", "fetch", "merge"] if exit_code == 0 else ["fetch", "fetch"],
                    )
                    self.assertNotIn("fixture-token", result.stdout + result.stderr)
                    self.assertFalse(list(root.glob("yoloforge-github-*")))
                    if exit_code:
                        self.assertIn("Exit 17", result.stderr)

    def test_version_selection_reserves_local_and_github_versions_without_importing_tags(self):
        # Execute the actual selector, not a second implementation of its rules.
        script = (ROOT / "scripts/deploy-local-main.sh").read_text()
        selector = script.split("tag=$(python3 - <<'PY'\n", 1)[1].split("\nPY\n", 1)[0]
        for workspace, references, expected in (
            (
                "0.2.100",
                ["refs/tags/v0.2.129", "refs/remotes/github-release/tags/v0.2.170"],
                "v0.2.171",
            ),
            (
                "0.2.100",
                ["refs/tags/v0.2.180", "refs/remotes/github-release/tags/v0.2.170"],
                "v0.2.181",
            ),
            ("0.3.0", ["refs/remotes/github-release/tags/v0.2.170"], "v0.3.1"),
            (
                "0.2.100",
                [
                    "refs/tags/v0.2.129",
                    "refs/remotes/github-release/tags/v0.2.129",
                    "refs/remotes/github-release/tags/v9.0.0-rc1",
                    "refs/remotes/other/tags/v9.0.0",
                ],
                "v0.2.130",
            ),
            ("0.2.100", [], "v0.2.101"),
        ):
            with (
                self.subTest(workspace=workspace, references=references),
                patch.object(
                    Path,
                    "read_text",
                    return_value=f'[workspace.package]\nversion = "{workspace}"\n',
                ),
                patch.object(
                    subprocess, "check_output", return_value="\n".join(references)
                ) as query,
            ):
                output = io.StringIO()
                with redirect_stdout(output):
                    exec(compile(selector, "deploy-local-main.sh:version-selector", "exec"), {})
                self.assertEqual(output.getvalue().strip(), expected)
                query.assert_called_once_with(
                    [
                        "git",
                        "for-each-ref",
                        "--format=%(refname)",
                        "refs/tags/",
                        "refs/remotes/github-release/tags/",
                    ],
                    text=True,
                )

    def test_exact_atomic_push_with_ephemeral_credentials_and_mandatory_preflight(self):
        calls = []
        temporary = []
        real_run = subprocess.run
        environment = {
            "PATH": os.environ["PATH"],
            "FACTORY_INPUT_GITHUB_USERNAME": "fixture-user",
            "FACTORY_INPUT_GITHUB_TOKEN": "fixture-secret",
            "GIT_TRACE": "1",
            "GIT_TRACE_CURL": "1",
            "GIT_CURL_VERBOSE": "1",
            "FACTORY_RELEASE_SKIP_TESTS": "true",
        }

        def run(command, *, env, check):
            calls.append(command)
            self.assertTrue(check)
            self.assertNotIn("FACTORY_INPUT_GITHUB_TOKEN", env)
            self.assertNotIn("FACTORY_INPUT_GITHUB_USERNAME", env)
            self.assertNotIn("fixture-secret", " ".join(command))
            self.assertNotIn("fixture-user", " ".join(command))
            for key in ("GIT_TRACE", "GIT_TRACE_CURL", "GIT_CURL_VERBOSE"):
                self.assertEqual(env[key], "0")
            if command[0] == "git":
                credential_file = Path(env["YOLOFORGE_GITHUB_CREDENTIALS"])
                temporary.append(credential_file.parent)
                self.assertEqual(credential_file.stat().st_mode & 0o777, 0o600)
                self.assertEqual(credential_file.parent.stat().st_mode & 0o777, 0o700)
                (helper,) = shlex.split(command[4].removeprefix("credential.helper=!"))
                for operation, expected in (
                    ("get", "username=fixture-user\npassword=fixture-secret\n"),
                    ("store", ""),
                    ("erase", ""),
                ):
                    answer = real_run(
                        [helper, operation], env=env, capture_output=True, text=True, check=True
                    )
                    self.assertEqual(answer.stdout, expected)
                self.assertEqual(env["GIT_ASKPASS"], "/bin/false")
                self.assertEqual(env["GIT_TERMINAL_PROMPT"], "0")
            return subprocess.CompletedProcess(command, 0)

        with (
            patch.dict(os.environ, environment, clear=True),
            patch.object(release.subprocess, "run", side_effect=run),
        ):
            release.push_release(COMMIT, "v1.2.3", TAG_OBJECT)
        self.assertEqual(len(calls), 2)
        self.assertEqual(calls[0], [sys.executable, "scripts/preflight.py", "--commit", COMMIT])
        self.assertEqual(calls[1][:4], ["git", "-c", "credential.helper=", "-c"])
        self.assertTrue(calls[1][4].startswith("credential.helper=!"))
        self.assertEqual(
            calls[1][5:],
            [
                "push",
                "--atomic",
                release.REPOSITORY,
                f"{COMMIT}:refs/heads/main",
                f"{TAG_OBJECT}:refs/tags/v1.2.3",
            ],
        )
        self.assertTrue(temporary)
        self.assertTrue(all(not path.exists() for path in temporary))

    def test_missing_or_invalid_credentials_never_start_preflight_or_push(self):
        for username, token in (
            ("", ""),
            ("user", ""),
            ("", "token"),
            ("user\n", "token"),
            ("user", "token\r"),
        ):
            with (
                self.subTest(username=username, token=token),
                patch.dict(
                    os.environ,
                    {
                        "FACTORY_INPUT_GITHUB_USERNAME": username,
                        "FACTORY_INPUT_GITHUB_TOKEN": token,
                    },
                    clear=True,
                ),
                patch.object(release.subprocess, "run") as run,
            ):
                with self.assertRaises(ValueError):
                    release.push_release(COMMIT, "v1.2.3", TAG_OBJECT)
                run.assert_not_called()

    def test_preflight_failure_prevents_push_and_push_failure_cleans_credentials(self):
        for failure in ("preflight", "push"):
            temporary = []

            def run(command, *, env, check):
                if command[0] == "git":
                    temporary.append(Path(env["YOLOFORGE_GITHUB_CREDENTIALS"]).parent)
                if failure == "preflight" or command[0] == "git":
                    raise subprocess.CalledProcessError(17, command)

            with (
                self.subTest(failure=failure),
                patch.dict(
                    os.environ,
                    {
                        "FACTORY_INPUT_GITHUB_USERNAME": "user",
                        "FACTORY_INPUT_GITHUB_TOKEN": "secret",
                    },
                    clear=True,
                ),
                patch.object(release.subprocess, "run", side_effect=run) as mocked,
            ):
                with self.assertRaises(subprocess.CalledProcessError):
                    release.push_release(COMMIT, "v1.2.3", TAG_OBJECT)
                self.assertEqual(mocked.call_count, 1 if failure == "preflight" else 2)
            self.assertTrue(all(not path.exists() for path in temporary))

    def test_invalid_refs_never_start_processes(self):
        for commit, tag, tag_object in (
            ("main", "v1.2.3", TAG_OBJECT),
            (COMMIT, "--all", TAG_OBJECT),
            (COMMIT, "v1.2.3", "HEAD"),
        ):
            with (
                self.subTest(commit=commit, tag=tag, tag_object=tag_object),
                patch.object(release.subprocess, "run") as run,
            ):
                with self.assertRaises(ValueError):
                    release.push_release(commit, tag, tag_object)
                run.assert_not_called()

    def test_manifest_declares_disabled_option_and_existing_value_keys(self):
        manifest = json.loads((ROOT / ".factory/release.json").read_text())
        (option,) = [item for item in manifest["attributes"] if item["key"] == "PUSH_GITHUB"]
        self.assertEqual(option["kind"], "checkbox")
        self.assertIs(option["default"], False)
        inputs = {item["key"]: item["kind"] for item in manifest["inputs"]}
        self.assertEqual(inputs["GITHUB_USERNAME"], "value")
        self.assertEqual(inputs["GITHUB_TOKEN"], "secret")


if __name__ == "__main__":
    unittest.main()
