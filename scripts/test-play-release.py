#!/usr/bin/env python3
"""Offline Play publishing and Factory release failure-path fixtures."""

import base64
import importlib.util
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import Mock, patch

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location(
    "play_bundle", ROOT / "scripts/publish-play-bundle.py"
)
publisher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(publisher)


def response(data):
    result = Mock(content=b"json")
    result.json.return_value = data
    return result


class PublisherTests(unittest.TestCase):
    def test_internal_completed_upload_and_commit_without_metadata(self):
        with tempfile.TemporaryDirectory() as raw:
            bundle = Path(raw) / "app.aab"
            bundle.write_bytes(b"fixture")
            session = Mock()
            session.post.side_effect = [
                response({"id": "edit"}),
                response({"versionCode": 123}),
                response({}),
                response({}),
            ]
            publisher.publish(session, bundle)
            self.assertEqual(
                [call.args[0] for call in session.post.call_args_list],
                [
                    f"{publisher.BASE}/edits",
                    f"{publisher.UPLOAD}/edits/edit/bundles",
                    f"{publisher.BASE}/edits/edit:validate",
                    f"{publisher.BASE}/edits/edit:commit",
                ],
            )
            session.put.assert_called_once_with(
                f"{publisher.BASE}/edits/edit/tracks/internal",
                json={
                    "track": "internal",
                    "releases": [{"versionCodes": ["123"], "status": "completed"}],
                },
                timeout=60,
            )
            session.delete.assert_not_called()

    def test_each_failed_stage_blocks_later_requests_and_cleans_up(self):
        for stage in range(5):  # edit, upload, track, validation, commit
            with self.subTest(stage=stage), tempfile.TemporaryDirectory() as raw:
                bundle = Path(raw) / "app.aab"
                bundle.write_bytes(b"fixture")
                session = Mock()
                count = 0

                def request(*args, **kwargs):
                    nonlocal count
                    current = count
                    count += 1
                    if current == stage:
                        raise RuntimeError("original failure")
                    return response({"id": "edit", "versionCode": 123})

                session.post.side_effect = request
                session.put.side_effect = request
                session.delete.side_effect = RuntimeError("cleanup failure")
                with self.assertRaisesRegex(RuntimeError, "original failure"):
                    publisher.publish(session, bundle)
                self.assertEqual(count, stage + 1)
                self.assertEqual(session.delete.call_count, int(stage > 0))

    def test_missing_bundle_and_invalid_upload_response_never_commit(self):
        with tempfile.TemporaryDirectory() as raw:
            bundle = Path(raw) / "app.aab"
            session = Mock()
            with self.assertRaises(FileNotFoundError):
                publisher.publish(session, bundle)
            session.post.assert_not_called()
            bundle.write_bytes(b"fixture")
            for value in ({}, {"versionCode": 0}, {"versionCode": "bad"}):
                session = Mock()
                session.post.side_effect = [response({"id": "edit"}), response(value)]
                with self.assertRaises((KeyError, ValueError)):
                    publisher.publish(session, bundle)
                session.put.assert_not_called()
                session.delete.assert_called_once()


class AndroidArtifactTests(unittest.TestCase):
    def run_build(self, artifact, skip_tests=False, wrong_signer=False):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            (root / "scripts").mkdir()
            script = root / "scripts/android-release.py"
            shutil.copyfile(ROOT / "scripts/android-release.py", script)
            (root / "Cargo.toml").write_text('[workspace.package]\nversion = "1.2.3"\n')
            (root / "android").mkdir()
            (root / "android/release-certificate.sha256").write_text("a" * 64)
            for name in ("apk/release/app-release.apk", "bundle/release/app-release.aab"):
                path = root / "android/app/build/outputs" / name
                path.parent.mkdir(parents=True)
                path.write_bytes(b"signed fixture")
            commands = []

            def run(command, **kwargs):
                commands.append(command)
                digest = ("b" if wrong_signer else "a") * 64
                stdout = (
                    f"certificate SHA-256 digest: {digest}\n"
                    if Path(command[0]).name == "apksigner"
                    else f"SHA256: {digest.upper()}\n"
                )
                return subprocess.CompletedProcess(command, 0, stdout=stdout)

            with (
                patch("android_signing.signing_environment", return_value={"JAVA_HOME": "/jdk"}),
                patch("subprocess.run", side_effect=run),
                patch(
                    "sys.argv",
                    [
                        str(script),
                        "--artifact",
                        artifact,
                        *(["--skip-tests"] if skip_tests else []),
                    ],
                ),
                patch("sys.stdout"),
            ):
                runpy.run_path(str(script), run_name="__main__")
            return commands, sorted(
                path.suffix for path in (root / "dist").iterdir() if path.suffix != ".sha256"
            )

    def test_only_requested_artifacts_are_built_and_verified_with_or_without_tests(self):
        for artifact in ("apk", "aab", "all"):
            for skip in (False, True):
                with self.subTest(artifact=artifact, skip=skip):
                    commands, outputs = self.run_build(artifact, skip)
                    apk, aab = artifact != "aab", artifact != "apk"
                    self.assertEqual(":app:assembleRelease" in commands[0], apk)
                    self.assertEqual(":app:bundleRelease" in commands[0], aab)
                    self.assertEqual(":app:lintRelease" in commands[0], not skip)
                    self.assertEqual(
                        sum(Path(cmd[0]).name == "apksigner" for cmd in commands), int(apk)
                    )
                    self.assertEqual(
                        sum(Path(cmd[0]).name == "jarsigner" for cmd in commands), int(aab)
                    )
                    self.assertEqual(
                        sum(Path(cmd[0]).name == "keytool" for cmd in commands), int(aab)
                    )
                    self.assertEqual(
                        outputs, sorted(([".apk"] if apk else []) + ([".aab"] if aab else []))
                    )

    def test_skip_tests_never_accepts_another_signer(self):
        for artifact in ("apk", "aab"):
            with (
                self.subTest(artifact=artifact),
                self.assertRaisesRegex(AssertionError, "signer differs"),
            ):
                self.run_build(artifact, skip_tests=True, wrong_signer=True)


class ReleaseSetupTests(unittest.TestCase):
    def run_fixture(
        self,
        play,
        failure="",
        resume=False,
        signing=None,
        release_identity=("fixture", "fixture"),
        skip_tests="false",
        push="false",
        github=None,
        github_only=False,
        pass_gate=False,
        rs9tm=False,
        windows=False,
        local=False,
    ):
        with tempfile.TemporaryDirectory() as raw:
            root = Path(raw)
            (root / "scripts").mkdir()
            tools = root / "bin"
            tools.mkdir()
            log = root / "calls"
            log.touch()
            cache = root / "runner project cache"
            cache.mkdir()

            def executable(path, text):
                path.write_text(text)
                path.chmod(0o755)

            executable(
                tools / "git",
                """#!/bin/bash
case "$1" in
symbolic-ref) echo refs/heads/main ;;
status) ;;
describe) echo v1.2.3 ;;
rev-parse) echo aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa ;;
show-ref|merge-base) ;;
show) echo '[workspace.package]'; echo 'version = "1.2.3"' ;;
*) exit 99 ;;
esac
""",
            )
            executable(tools / "cargo", "#!/bin/bash\nexit 99\n")
            for tool in ("ssh", "scp"):
                executable(tools / tool, "#!/bin/bash\nexit 99\n")
            if rs9tm:
                # The shared temp can create directories but cannot store key data.
                executable(
                    tools / "mktemp",
                    """#!/bin/bash
if [[ $* == -d ]]; then
    directory=$(command -p mktemp -d)
    ln -s /dev/full "$directory/rs9tm.key"
    printf '%s\\n' "$directory"
else
    command -p mktemp "$@"
fi
""",
                )
                for tool in ("docker", "ssh", "scp"):
                    executable(tools / tool, "#!/bin/bash\nexit 99\n")
                (root / "scripts/release-rs9tm-ssh.sh").write_bytes(
                    (ROOT / "scripts/release-rs9tm-ssh.sh").read_bytes()
                )
            # Only inert setup and gate fixtures; no downloads, tags or uploads.
            executable(
                tools / "python3",
                f"""#!{sys.executable}
import os, pathlib, sys
args = sys.argv[1:]
if args[0] != "scripts/push-github-release.py":
    assert "FACTORY_INPUT_GITHUB_TOKEN" not in os.environ
    assert "FACTORY_INPUT_GITHUB_USERNAME" not in os.environ
log = pathlib.Path(os.environ["CALL_LOG"])
with log.open("a") as out:
    out.write(" ".join(args) + "\\n")
if args[:2] == ["-m", "venv"]:
    if os.environ["FAIL"] == "venv":
        sys.exit(41)
    target = pathlib.Path(args[2]) / "bin"
    target.mkdir(parents=True)
    (target / "python").symlink_to(pathlib.Path(__file__).resolve())
elif args[:2] == ["-m", "pip"]:
    if os.environ["FAIL"] == "pip":
        sys.exit(42)
elif args[0] == "-c" and "AuthorizedSession" in args[1]:
    if os.environ["FAIL"] == "import":
        sys.exit(43)
elif args[0] == "scripts/release-check.py":
    if os.environ["PASS_GATE"] != "true":
        sys.exit(73)
    if "--binaries" in args:
        print("/fixture/runner")
elif args[0] == "scripts/release_gui_local.py":
    pass
elif args[0] == "scripts/release_windows.py":
    if os.environ["FAIL"] == "windows-check" and "--check" in args:
        sys.exit(47)
    if os.environ["FAIL"] == "windows-install" and "--binaries" in args:
        sys.exit(48)
elif args[0] == "scripts/push-github-release.py":
    assert os.environ["FACTORY_INPUT_GITHUB_USERNAME"] == "fixture-user"
    assert os.environ["FACTORY_INPUT_GITHUB_TOKEN"] == "fixture-token"
    if os.environ["FAIL"] == "push" and "--prepare" not in args:
        sys.exit(45)
    if os.environ["FAIL"] == "github-prepare" and "--prepare" in args:
        sys.exit(46)
elif args == ["scripts/android-release.py", "--check-signing"]:
    if os.environ["FAIL"] == "signing":
        sys.exit(44)
    if os.environ.get("YOLOFORGE_ANDROID_SIGNING_DIR"):
        os.execv({sys.executable!r}, [{sys.executable!r}, {str(ROOT / "scripts/android-release.py")!r}, "--check-signing"])
elif args[0] == "scripts/android_signing.py":
    os.execv({sys.executable!r}, [{sys.executable!r}, {str(ROOT / "scripts/android_signing.py")!r}, *args[1:]])
elif args[0] == "-":
    os.execv({sys.executable!r}, [{sys.executable!r}, *args])
elif args[0] == "-c":
    print("1.2.3")
else:
    sys.exit(98)
""",
            )
            executable(
                root / "scripts/deploy-local-main.sh",
                """#!/bin/bash
set -euo pipefail
if [[ $FACTORY_RELEASE_DEPLOY_RS9TM == true ]]; then
    [[ ${TMPDIR%/*} -ef $FACTORY_PROJECT_CACHE ]]
    [[ $TMP == "$TMPDIR" && $TEMP == "$TMPDIR" ]]
    [[ $YOLOFORGE_RELEASE_SSH_KEY_FILE == "$TMPDIR/rs9tm.key" ]]
    [[ $(<"$YOLOFORGE_RELEASE_SSH_KEY_FILE") == "fixture SSH key" ]]
    [[ ! -v FACTORY_INPUT_SSH_RS9TM_KEY ]]
fi
if [[ $1 == --queue ]]; then
    printf 'queue %s\\n' "$2" >> "$CALL_LOG"
else
    printf 'prepare\\n' >> "$CALL_LOG"
fi
""",
            )
            env = dict(
                os.environ,
                PATH=f"{tools}:{os.environ['PATH']}",
                CALL_LOG=str(log),
                FAIL=failure,
                PASS_GATE=str(pass_gate).lower(),
                FACTORY_RELEASE_ID=release_identity[0],
                FACTORY_RELEASE_RUNNER_ID=release_identity[1],
                FACTORY_PROJECT_CACHE=str(cache),
                FACTORY_RELEASE_DEPLOY_RS9TM=str(rs9tm).lower(),
                FACTORY_INPUT_SSH_RS9TM_KEY="fixture SSH key",
                FACTORY_INPUT_SSH_RS9TM_HOST="example.invalid",
                FACTORY_INPUT_SSH_RS9TM_USER="fixture",
                FACTORY_INPUT_SSH_RS9TM_PORT="22",
                FACTORY_RELEASE_DEPLOY_RUNNER_LOCAL="false",
                FACTORY_RELEASE_DEPLOY_WINDOWS=str(windows).lower(),
                FACTORY_RELEASE_PUSH_GITHUB=push,
                FACTORY_RELEASE_DEPLOY_PLAY_INTERNAL=str(play).lower(),
                FACTORY_RELEASE_SKIP_TESTS=skip_tests,
                FACTORY_INPUT_ANDROID_PLAY_PUBLISHING='{"type":"service_account","client_email":"fixture","private_key":"fixture"}',
                FACTORY_RELEASE_RESUME_TAG="v1.2.3" if resume else "",
            )
            for name in list(env):
                if name.startswith(
                    (
                        "YOLOFORGE_ANDROID_",
                        "FACTORY_INPUT_ANDROID_KEY",
                        "FACTORY_INPUT_ANDROID_STORE",
                    )
                ):
                    env.pop(name)
            env.update(signing or {})
            env.pop("FACTORY_INPUT_GITHUB_USERNAME", None)
            env.pop("FACTORY_INPUT_GITHUB_TOKEN", None)
            env.update(github or {})
            for name in ("FACTORY_RELEASE_ID", "FACTORY_RELEASE_RUNNER_ID"):
                if env[name] is None:
                    env.pop(name)
            # Select local instead of Play to exercise the non-Play path.
            if local or (not play and not github_only and not rs9tm and not windows):
                env["FACTORY_RELEASE_DEPLOY_RUNNER_LOCAL"] = "true"
                executable(
                    root / "scripts/release-runner-local.sh",
                    '#!/bin/bash\nprintf "local-runner %s\\n" "$1" >> "$CALL_LOG"\n',
                )
            result = subprocess.run(
                ["bash", str(ROOT / ".factory/release.sh")],
                cwd=root,
                env=env,
                capture_output=True,
                timeout=10,
            )
            self.assertEqual(list(cache.iterdir()), [], "release scratch must be removed")
            return result, log.read_text()

    def test_windows_only_and_combined_targets_verify_the_same_new_or_resumed_commit(self):
        for resume in (False, True):
            for local in (False, True):
                with self.subTest(resume=resume, local=local):
                    result, calls = self.run_fixture(
                        False,
                        resume=resume,
                        windows=True,
                        local=local,
                        pass_gate=True,
                        skip_tests="true",
                    )
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertIn("scripts/release_windows.py --check\n", calls)
                    self.assertIn("--product windows-desktop", calls)
                    self.assertIn("--skip-tests", calls)
                    install = (
                        "scripts/release_windows.py --binaries /fixture/runner --commit " + "a" * 40
                    )
                    self.assertIn(install, calls)
                    self.assertNotIn("android-release.py", calls)
                    self.assertNotIn("--product server", calls)
                    self.assertEqual("local-runner --check" in calls, local)
                    if local:
                        self.assertLess(calls.index(install), calls.index("local-runner /fixture"))
                        self.assertIn(
                            "scripts/release_gui_local.py --binaries /fixture/runner", calls
                        )

    def test_failed_windows_setup_or_install_never_schedules_a_local_restart(self):
        for failure, code in (("windows-check", 47), ("windows-install", 48)):
            with self.subTest(failure=failure):
                result, calls = self.run_fixture(
                    False, windows=True, local=True, pass_gate=True, failure=failure
                )
                self.assertEqual(result.returncode, code, result.stderr)
                self.assertNotIn("local-runner /fixture", calls)
                self.assertNotIn("release_gui_local.py --binaries", calls)
                if failure == "windows-check":
                    self.assertNotIn("prepare\n", calls)

    @unittest.skipUnless(Path("/dev/full").exists(), "requires a device that refuses writes")
    def test_rs9tm_key_and_child_tools_use_project_cache_when_system_temp_refuses_writes(self):
        result, calls = self.run_fixture(False, rs9tm=True, pass_gate=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("prepare\n", calls)
        self.assertIn("queue v1.2.3\n", calls)
        self.assertNotIn(b"fixture SSH key", result.stdout + result.stderr)

    def test_optional_github_push_and_credentials_do_not_affect_other_targets(self):
        credentials = {
            "FACTORY_INPUT_GITHUB_USERNAME": "fixture-user",
            "FACTORY_INPUT_GITHUB_TOKEN": "fixture-token",
        }
        for github in (None, credentials):
            with self.subTest(github=bool(github)):
                result, calls = self.run_fixture(False, github=github, pass_gate=True)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertNotIn("push-github-release.py", calls)
                self.assertNotIn(b"fixture-token", result.stdout + result.stderr)

    def test_github_push_alone_supports_new_and_resumed_releases(self):
        for resume in (False, True):
            with self.subTest(resume=resume):
                result, calls = self.run_fixture(
                    False,
                    resume=resume,
                    push="true",
                    github_only=True,
                    pass_gate=True,
                    github={
                        "FACTORY_INPUT_GITHUB_USERNAME": "fixture-user",
                        "FACTORY_INPUT_GITHUB_TOKEN": "fixture-token",
                    },
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(
                    "scripts/push-github-release.py --commit "
                    + "a" * 40
                    + " --tag v1.2.3 --tag-object "
                    + "a" * 40,
                    calls,
                )
                self.assertEqual("prepare\n" in calls, not resume)
                synchronization = "scripts/push-github-release.py --prepare\n"
                if resume:
                    self.assertNotIn(synchronization, calls)
                else:
                    self.assertLess(calls.index(synchronization), calls.index("\nprepare\n"))
                    self.assertLess(
                        calls.index("\nprepare\n"), calls.index("scripts/release-check.py")
                    )
                self.assertNotIn("--scope native", calls)
                self.assertNotIn("local-runner", calls)

    def test_github_reconciliation_failure_prevents_versioning_and_publication(self):
        result, calls = self.run_fixture(
            False,
            failure="github-prepare",
            push="true",
            github_only=True,
            pass_gate=True,
            github={
                "FACTORY_INPUT_GITHUB_USERNAME": "fixture-user",
                "FACTORY_INPUT_GITHUB_TOKEN": "fixture-token",
            },
        )
        self.assertEqual(result.returncode, 46, result.stderr)
        self.assertEqual(calls, "scripts/push-github-release.py --prepare\n")
        self.assertNotIn(b"fixture-token", result.stdout + result.stderr)

    def test_github_credentials_are_required_only_for_enabled_option(self):
        for github, missing in (
            ({}, "GITHUB_USERNAME"),
            ({"FACTORY_INPUT_GITHUB_USERNAME": "fixture-user"}, "GITHUB_TOKEN"),
        ):
            with self.subTest(missing=missing):
                result, calls = self.run_fixture(False, push="true", github=github)
                self.assertEqual(result.returncode, 1)
                self.assertIn(missing.encode(), result.stderr)
                self.assertEqual(calls, "")
        result, calls = self.run_fixture(False, push="invalid")
        self.assertEqual(result.returncode, 1)
        self.assertEqual(calls, "")

    def test_github_push_failure_stops_before_deployment(self):
        result, calls = self.run_fixture(
            False,
            failure="push",
            push="true",
            pass_gate=True,
            github={
                "FACTORY_INPUT_GITHUB_USERNAME": "fixture-user",
                "FACTORY_INPUT_GITHUB_TOKEN": "fixture-token",
            },
        )
        self.assertEqual(result.returncode, 45, result.stderr)
        self.assertIn("push-github-release.py", calls)
        self.assertIn("local-runner --check", calls)
        self.assertNotIn("local-runner /fixture", calls)

    def test_failed_release_gate_prevents_github_push(self):
        for resume in (False, True):
            with self.subTest(resume=resume):
                result, calls = self.run_fixture(
                    False,
                    resume=resume,
                    push="true",
                    github_only=True,
                    github={
                        "FACTORY_INPUT_GITHUB_USERNAME": "fixture-user",
                        "FACTORY_INPUT_GITHUB_TOKEN": "fixture-token",
                    },
                )
                self.assertEqual(result.returncode, 73, result.stderr)
                self.assertNotIn("push-github-release.py --commit", calls)

    def test_missing_release_identity_still_blocks_new_and_resumed_paths(self):
        for resume in (False, True):
            for identity in (
                ("", ""),
                ("fixture", ""),
                ("", "fixture"),
                (None, None),
                ("fixture", None),
                (None, "fixture"),
            ):
                with self.subTest(resume=resume, identity=identity):
                    result, calls = self.run_fixture(True, resume=resume, release_identity=identity)
                    self.assertEqual(result.returncode, 1, result.stderr)
                    self.assertIn("Dieses Skript über Factory".encode(), result.stderr)
                    missing = " ".join(
                        name
                        for name, value in zip(
                            ("FACTORY_RELEASE_ID", "FACTORY_RELEASE_RUNNER_ID"), identity
                        )
                        if not value
                    )
                    self.assertIn(
                        f"Release-Umgebung unvollständig; fehlt: {missing}\n".encode(),
                        result.stderr,
                    )
                    self.assertNotIn(b"fixture", result.stderr + result.stdout)
                    self.assertEqual(calls, "", "No setup, preparation or publication")

    def test_skip_tests_is_forwarded_to_new_and_resumed_release_gates(self):
        for resume in (False, True):
            with self.subTest(resume=resume):
                result, calls = self.run_fixture(True, resume=resume, skip_tests="true")
                self.assertEqual(result.returncode, 73, result.stderr)
                self.assertIn("--skip-tests", calls)
                self.assertIn("scripts/android-release.py --check-signing", calls)
        result, calls = self.run_fixture(True, skip_tests="invalid")
        self.assertEqual(result.returncode, 1)
        self.assertIn(b"skipTests", result.stderr)
        self.assertEqual(calls, "")

    def test_new_and_resumed_release_use_isolated_tools_before_gate(self):
        for resume in (False, True):
            with self.subTest(resume=resume):
                result, calls = self.run_fixture(True, resume=resume)
                self.assertEqual(result.returncode, 73, result.stderr)
                self.assertIn("google-auth==2.40.3 requests==2.32.5", calls)
                self.assertIn("scripts/release-check.py --scope source --scope android", calls)
                self.assertNotIn("--scope native", calls)
                self.assertNotIn("--product", calls)
                self.assertEqual("--require" in calls, not resume)
                self.assertEqual("prepare\n" in calls, not resume)
                self.assertNotIn("publish-play-bundle.py", calls)

    def test_setup_failure_stops_before_prepare_or_gate_on_both_paths(self):
        for resume in (False, True):
            for failure, code in (("venv", 41), ("pip", 42), ("import", 43)):
                with self.subTest(resume=resume, failure=failure):
                    result, calls = self.run_fixture(True, failure, resume)
                    self.assertEqual(result.returncode, code, result.stderr)
                    self.assertNotIn("prepare\n", calls)
                    self.assertNotIn("release-check.py", calls)

    def test_non_play_release_never_sets_up_play_tools(self):
        result, calls = self.run_fixture(False)
        self.assertEqual(result.returncode, 73, result.stderr)
        self.assertNotIn("venv", calls)
        self.assertNotIn("pip", calls)
        self.assertNotIn("android-release.py", calls)
        self.assertNotIn("android_signing.py", calls)
        self.assertIn(
            "scripts/release-check.py --scope source --scope native --product local-runner --require",
            calls,
        )
        self.assertNotIn("--scope android", calls)

    def test_missing_signing_blocks_only_android_before_prepare_on_both_paths(self):
        for play in (False, True):
            for resume in (False, True):
                with self.subTest(play=play, resume=resume):
                    result, calls = self.run_fixture(play, "signing", resume)
                    if play:
                        self.assertEqual(result.returncode, 44, result.stderr)
                        self.assertIn("scripts/android-release.py --check-signing", calls)
                        for forbidden in ("prepare\n", "release-check.py", "venv", "pip"):
                            self.assertNotIn(forbidden, calls)
                    else:
                        self.assertEqual(result.returncode, 73, result.stderr)
                        self.assertNotIn("android", calls)

    def test_factory_signing_import_and_cleanup_on_new_and_resumed_release(self):
        secrets = {
            # MIME-style wrapping reproduces output from ordinary base64 tools.
            "FACTORY_INPUT_ANDROID_KEYSTORE_BASE64": base64.encodebytes(b"inert existing key" * 20)
            .decode()
            .replace("\n", "\r\n"),
            "FACTORY_INPUT_ANDROID_STORE_PASSWORD": "private-password",
            "FACTORY_INPUT_ANDROID_KEY_ALIAS": "existing",
        }
        for resume in (False, True):
            for invalid in (False, True):
                with self.subTest(resume=resume, invalid=invalid):
                    supplied = dict(secrets)
                    if invalid:
                        supplied["FACTORY_INPUT_ANDROID_KEYSTORE_BASE64"] = "private-invalid"
                    result, calls = self.run_fixture(True, resume=resume, signing=supplied)
                    self.assertEqual(result.returncode, 1 if invalid else 73, result.stderr)
                    imported = next(
                        line
                        for line in calls.splitlines()
                        if line.startswith("scripts/android_signing.py ")
                    )
                    self.assertFalse(Path(imported.split(" ", 1)[1]).parent.exists())
                    self.assertNotIn(b"private-", result.stderr + result.stdout)
                    if invalid:
                        for forbidden in ("prepare\n", "release-check.py", "venv", "pip"):
                            self.assertNotIn(forbidden, calls)
                    else:
                        self.assertLess(
                            calls.index("scripts/android_signing.py"),
                            calls.index("scripts/android-release.py --check-signing"),
                        )


if __name__ == "__main__":
    unittest.main()
