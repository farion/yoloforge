#!/usr/bin/env python3
"""Offline tests: no Git commands, network, services or release execution."""
import importlib.util
import json
import os
from pathlib import Path
import shlex
import subprocess
import sys
import unittest
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("push_github", ROOT / "scripts/push-github-release.py")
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
            if command[5] == "for-each-ref":
                self.assertEqual(kwargs, {"capture_output": True, "text": True})
                return subprocess.CompletedProcess(command, 0, stdout="")
            if command[5] == "fetch" and "--stdin" in command:
                self.assertEqual(kwargs, {
                    "text": True, "input": "refs/tags/*:refs/tags/*\n"})
            return subprocess.CompletedProcess(command, 0)

        with patch.dict(os.environ, {
                "FACTORY_INPUT_GITHUB_USERNAME": "user",
                "FACTORY_INPUT_GITHUB_TOKEN": "secret"}, clear=True), patch.object(
                release.subprocess, "run", side_effect=run):
            release.prepare_release()
        self.assertEqual(calls, [
            ["fetch", "--no-tags", release.REPOSITORY, "refs/heads/main"],
            ["for-each-ref", "--format=%(refname)", "refs/tags/"],
            ["fetch", "--no-tags", "--no-write-fetch-head", "--stdin", release.REPOSITORY],
            ["merge", "--no-edit", "--no-stat", "FETCH_HEAD"],
        ])
        self.assertTrue(all(not path.exists() for path in temporary))

    def test_prepare_excludes_all_existing_tags_without_overwriting_or_ignoring_errors(self):
        # Historical collisions from the failed release, plus an identical
        # tag and a local-only tag: all local refs must remain untouched.
        local_tags = [
            "refs/tags/v0.2.108", "refs/tags/v0.2.109",
            "refs/tags/v0.2.122", "refs/tags/v0.2.129",
            "refs/tags/v0.2.170", "refs/tags/local-only",
        ]
        calls = []

        def run(command, *, env, check, **kwargs):
            self.assertTrue(check)
            args = command[5:]
            calls.append(args)
            if args[0] == "for-each-ref":
                return subprocess.CompletedProcess(
                    command, 0, stdout="\n".join(local_tags) + "\n")
            if args[0] == "fetch" and "--stdin" in args:
                self.assertEqual(args, [
                    "fetch", "--no-tags", "--no-write-fetch-head", "--stdin",
                    release.REPOSITORY])
                self.assertEqual(kwargs, {"text": True, "input": "\n".join([
                    "refs/tags/*:refs/tags/*",
                    *("^" + tag for tag in local_tags),
                ]) + "\n"})
                # The wildcard still includes remote-only versions, while
                # exclusions do not depend on tag type or object identity.
                self.assertNotIn("^refs/tags/v0.2.171", kwargs["input"])
            return subprocess.CompletedProcess(command, 0)

        with patch.dict(os.environ, {
                "FACTORY_INPUT_GITHUB_USERNAME": "user",
                "FACTORY_INPUT_GITHUB_TOKEN": "secret"}, clear=True), patch.object(
                release.subprocess, "run", side_effect=run):
            release.prepare_release()
        self.assertEqual(len(calls), 4)
        self.assertEqual(calls[-1], ["merge", "--no-edit", "--no-stat", "FETCH_HEAD"])

    def test_prepare_stops_on_fetch_ref_listing_or_merge_errors(self):
        for failing_call in (1, 2, 3, 4):
            calls = []
            temporary = []

            def run(command, *, env, check, **kwargs):
                calls.append(command)
                temporary.append(Path(env["YOLOFORGE_GITHUB_CREDENTIALS"]).parent)
                if len(calls) == failing_call:
                    raise subprocess.CalledProcessError(1, command)
                return subprocess.CompletedProcess(command, 0, stdout="")

            with self.subTest(failing_call=failing_call), patch.dict(os.environ, {
                    "FACTORY_INPUT_GITHUB_USERNAME": "user",
                    "FACTORY_INPUT_GITHUB_TOKEN": "secret"}, clear=True), patch.object(
                    release.subprocess, "run", side_effect=run):
                with self.assertRaises(subprocess.CalledProcessError):
                    release.prepare_release()
            self.assertEqual(len(calls), failing_call)
            self.assertTrue(all(not path.exists() for path in temporary))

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
                helper, = shlex.split(command[4].removeprefix("credential.helper=!"))
                for operation, expected in (
                        ("get", "username=fixture-user\npassword=fixture-secret\n"),
                        ("store", ""), ("erase", "")):
                    answer = real_run([helper, operation], env=env,
                                      capture_output=True, text=True, check=True)
                    self.assertEqual(answer.stdout, expected)
                self.assertEqual(env["GIT_ASKPASS"], "/bin/false")
                self.assertEqual(env["GIT_TERMINAL_PROMPT"], "0")
            return subprocess.CompletedProcess(command, 0)

        with patch.dict(os.environ, environment, clear=True), patch.object(
                release.subprocess, "run", side_effect=run):
            release.push_release(COMMIT, "v1.2.3", TAG_OBJECT)
        self.assertEqual(len(calls), 2)
        self.assertEqual(calls[0], [sys.executable, "scripts/preflight.py", "--commit", COMMIT])
        self.assertEqual(calls[1][:4], ["git", "-c", "credential.helper=", "-c"])
        self.assertTrue(calls[1][4].startswith("credential.helper=!"))
        self.assertEqual(calls[1][5:], [
            "push", "--atomic", release.REPOSITORY,
            f"{COMMIT}:refs/heads/main", f"{TAG_OBJECT}:refs/tags/v1.2.3"],
        )
        self.assertTrue(temporary)
        self.assertTrue(all(not path.exists() for path in temporary))

    def test_missing_or_invalid_credentials_never_start_preflight_or_push(self):
        for username, token in (("", ""), ("user", ""), ("", "token"),
                                ("user\n", "token"), ("user", "token\r")):
            with self.subTest(username=username, token=token), patch.dict(
                    os.environ, {"FACTORY_INPUT_GITHUB_USERNAME": username,
                                 "FACTORY_INPUT_GITHUB_TOKEN": token}, clear=True), patch.object(
                    release.subprocess, "run") as run:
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

            with self.subTest(failure=failure), patch.dict(
                    os.environ, {"FACTORY_INPUT_GITHUB_USERNAME": "user",
                                 "FACTORY_INPUT_GITHUB_TOKEN": "secret"}, clear=True), patch.object(
                    release.subprocess, "run", side_effect=run) as mocked:
                with self.assertRaises(subprocess.CalledProcessError):
                    release.push_release(COMMIT, "v1.2.3", TAG_OBJECT)
                self.assertEqual(mocked.call_count, 1 if failure == "preflight" else 2)
            self.assertTrue(all(not path.exists() for path in temporary))

    def test_invalid_refs_never_start_processes(self):
        for commit, tag, tag_object in (("main", "v1.2.3", TAG_OBJECT),
                                         (COMMIT, "--all", TAG_OBJECT),
                                         (COMMIT, "v1.2.3", "HEAD")):
            with self.subTest(commit=commit, tag=tag, tag_object=tag_object), patch.object(
                    release.subprocess, "run") as run:
                with self.assertRaises(ValueError):
                    release.push_release(commit, tag, tag_object)
                run.assert_not_called()

    def test_manifest_declares_disabled_option_and_existing_value_keys(self):
        manifest = json.loads((ROOT / ".factory/release.json").read_text())
        option, = [item for item in manifest["attributes"] if item["key"] == "PUSH_GITHUB"]
        self.assertEqual(option["kind"], "checkbox")
        self.assertIs(option["default"], False)
        inputs = {item["key"]: item["kind"] for item in manifest["inputs"]}
        self.assertEqual(inputs["GITHUB_USERNAME"], "value")
        self.assertEqual(inputs["GITHUB_TOKEN"], "secret")


if __name__ == "__main__":
    unittest.main()
