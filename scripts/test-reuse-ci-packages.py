#!/usr/bin/env python3
"""Offline tests for release acceleration: no builds, Git, services or network."""

import hashlib
import importlib.util
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import preflight

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location("reuse_ci", ROOT / "scripts/reuse-ci-packages.py")
reuse_ci = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(reuse_ci)
COMMIT = "a" * 40
REPO = "example/yoloforge"
VERSION = "v1.2.3"


class ReuseTests(unittest.TestCase):
    def run_fixture(self, **changes):
        return dict(
            id=42,
            head_sha=COMMIT,
            head_branch="main",
            event="push",
            status="completed",
            conclusion="success",
            path=".github/workflows/ci.yml",
            head_repository={"full_name": REPO},
            **changes,
        )

    def artifacts(self):
        return [{"name": name, "expired": False} for name in sorted(reuse_ci.ARTIFACTS)]

    def responses(self, run=None, artifacts=None):
        return [
            {"workflow_runs": [run or self.run_fixture()]},
            {"artifacts": self.artifacts() if artifacts is None else artifacts},
        ]

    def write_packages(self, directory, version=VERSION):
        for name in reuse_ci.verify_release.native_assets(version):
            data = name.encode()
            (directory / name).write_bytes(data)
            digest = hashlib.sha256(data).hexdigest()
            (directory / (name + ".sha256")).write_text(f"{digest}  {name}\n")

    def test_only_exact_commit_successful_same_repository_main_push_is_trusted(self):
        run = self.run_fixture()
        self.assertTrue(reuse_ci.trusted_run(run, REPO, COMMIT))
        for key, value in [
            ("head_sha", "b" * 40),
            ("head_branch", "feature"),
            ("event", "pull_request"),
            ("event", "workflow_dispatch"),
            ("conclusion", "failure"),
            ("status", "in_progress"),
            ("path", ".github/workflows/build.yml"),
            ("head_repository", {"full_name": "foreign/repo"}),
            ("head_repository", None),
        ]:
            with self.subTest(key=key, value=value):
                self.assertFalse(reuse_ci.trusted_run(dict(run, **{key: value}), REPO, COMMIT))

    def test_missing_expired_and_duplicate_artifacts_trigger_native_build(self):
        artifacts = self.artifacts()
        for items in [
            artifacts[:-1],
            [dict(item, expired=True) for item in artifacts],
            artifacts + [artifacts[0]],
        ]:
            with (
                self.subTest(items=items),
                tempfile.TemporaryDirectory() as raw,
                patch.object(reuse_ci, "api", side_effect=self.responses(artifacts=items)),
                patch.object(reuse_ci, "gh") as gh,
            ):
                output = Path(raw) / "packages"
                self.assertFalse(reuse_ci.reuse(REPO, COMMIT, VERSION, output))
                self.assertFalse(output.exists())
                gh.assert_not_called()

    def test_success_downloads_all_platforms_and_checks_exact_version_and_checksums(self):
        with tempfile.TemporaryDirectory() as raw:
            output = Path(raw) / "packages"
            downloaded = []

            def download(*args, **kwargs):
                downloaded.append(args[args.index("--name") + 1])
                self.write_packages(Path(args[args.index("--dir") + 1]))
                return ""

            with (
                patch.object(reuse_ci, "api", side_effect=self.responses()) as api,
                patch.object(reuse_ci, "gh", side_effect=download),
            ):
                self.assertTrue(reuse_ci.reuse(REPO, COMMIT, VERSION, output))
            self.assertCountEqual(downloaded, reuse_ci.ARTIFACTS)
            reuse_ci.verify_release.verify_assets(
                output, reuse_ci.verify_release.native_assets(VERSION)
            )
            self.assertIn(f"head_sha={COMMIT}", api.call_args_list[0].args[0])

    def test_no_successful_run_or_api_failure_falls_back_without_download(self):
        for answers in [
            [{"workflow_runs": []}],
            [{"workflow_runs": [dict(self.run_fixture(), conclusion="failure")]}],
            subprocess.CalledProcessError(1, ["gh"]),
            subprocess.TimeoutExpired(["gh"], 60),
        ]:
            with (
                self.subTest(answers=answers),
                tempfile.TemporaryDirectory() as raw,
                patch.object(reuse_ci, "api", side_effect=answers),
                patch.object(reuse_ci, "gh") as gh,
            ):
                output = Path(raw) / "packages"
                self.assertFalse(reuse_ci.reuse(REPO, COMMIT, VERSION, output))
                self.assertFalse(output.exists())
                gh.assert_not_called()

    def test_bad_download_never_publishes_partial_assets(self):
        for damage in ("version", "checksum", "missing", "extra", "empty", "directory", "download"):
            with self.subTest(damage=damage), tempfile.TemporaryDirectory() as raw:
                output = Path(raw) / "packages"

                def download(*args, **kwargs):
                    if damage == "download":
                        raise subprocess.CalledProcessError(1, ["gh", "run", "download"])
                    staging = Path(args[args.index("--dir") + 1])
                    self.write_packages(staging, "v9.9.9" if damage == "version" else VERSION)
                    name = sorted(reuse_ci.verify_release.native_assets(VERSION))[0]
                    if damage == "checksum":
                        (staging / name).write_bytes(b"corrupted")
                    elif damage == "missing":
                        (staging / name).unlink()
                    elif damage == "extra":
                        (staging / "unexpected").write_bytes(b"extra")
                    elif damage == "empty":
                        (staging / name).write_bytes(b"")
                    elif damage == "directory":
                        (staging / "nested").mkdir(exist_ok=True)
                    return ""

                with (
                    patch.object(reuse_ci, "api", side_effect=self.responses()),
                    patch.object(reuse_ci, "gh", side_effect=download),
                ):
                    self.assertFalse(reuse_ci.reuse(REPO, COMMIT, VERSION, output))
                self.assertFalse(output.exists())

    def test_artifact_listing_is_paginated(self):
        unrelated = [{"name": f"other-{index}", "expired": False} for index in range(100)]
        answers = self.responses(artifacts=unrelated) + [{"artifacts": self.artifacts()}]
        with (
            tempfile.TemporaryDirectory() as raw,
            patch.object(reuse_ci, "api", side_effect=answers) as api,
            patch.object(reuse_ci, "gh", side_effect=subprocess.TimeoutExpired(["gh"], 180)),
        ):
            self.assertFalse(reuse_ci.reuse(REPO, COMMIT, VERSION, Path(raw) / "packages"))
        self.assertIn("page=2", api.call_args.args[0])

    def test_release_plan_retains_tests_warning_gate_and_uncovered_compile_targets(self):
        normal = [command for _, command in preflight.checks(["native"], "target")]
        optimized = [command for _, command in preflight.checks(["native"], "target", release=True)]
        self.assertEqual(
            [cmd for cmd in normal if cmd[:2] != ["cargo", "check"]],
            [cmd for cmd in optimized if cmd[:2] != ["cargo", "check"]],
        )
        self.assertIn([*preflight.CORE_RUST_CHECK, "--target", "target"], optimized)
        self.assertNotIn("--workspace", str(optimized))
        self.assertIn(
            [
                "cargo",
                "check",
                "--locked",
                "-p",
                "factoryd",
                "-p",
                "factory-opencode-spike",
                "--all-targets",
                "--target",
                "target",
            ],
            optimized,
        )

    def test_workflows_wire_caches_fallback_and_publish_after_intentionally_skipped_build(self):
        workflows = ROOT / ".github/workflows"
        build = (workflows / "build.yml").read_text()
        release = (workflows / "release.yml").read_text()
        ci = (workflows / "ci.yml").read_text()
        self.assertIn("Swatinem/rust-cache@", build)
        self.assertIn("native-${{ matrix.runner }}-${{ matrix.target }}", build)
        self.assertIn("YOLOFORGE_RELEASE_CHECKS: 'true'", build)
        self.assertIn(
            "needs.reuse.result != 'success' || needs.reuse.outputs.reused != 'true'", release
        )
        self.assertIn(
            "needs.reuse.result == 'success' && needs.reuse.outputs.reused == 'true'", release
        )
        self.assertIn("needs.build.result == 'skipped'", release)
        self.assertEqual(release.count("name: reused-native"), 2)
        self.assertIn("needs.android.result == 'success'", release)
        self.assertIn("needs.validate.result == 'success'", release)
        self.assertIn("actions: read", release)
        self.assertIn('reuse-ci-packages.py --commit "$RELEASE_COMMIT"', release)
        self.assertEqual(release.count("ref: ${{ needs.validate.outputs.commit }}"), 4)
        for text in (ci, release):
            self.assertIn("gradle/actions/setup-gradle@", text)
        self.assertIn("cache-read-only: true", release)
        self.assertIn("org.gradle.caching=true", (ROOT / "android/gradle.properties").read_text())


if __name__ == "__main__":
    unittest.main()
