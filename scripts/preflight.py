#!/usr/bin/env python3
"""Shared local/CI checks; never starts PostgreSQL or a Factory service."""
import argparse
import os
import re
from pathlib import Path
import shlex
import subprocess
import sys
import tarfile
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
SCOPES = ("source", "native", "android")
INTEGRATION_TIMEOUT = 30
# Legacy integration fixtures exercise a live Factory backed by PostgreSQL.
# Neither local checks nor CI run these; domain decisions are tested offline.
POSTGRES_RUNNER_TESTS = (
    "project_sync::tests::two_runners_converge_on_confirmed_cache_without_mutating_local_checkouts",
    "project_sync::tests::project_sync_large_first_import_starts_intent_on_confirmed_commit",
)


def source_checks(verify_java=False):
    python = sys.executable
    return [
        [python, "docs/api/generate.py", "--check"],
        [python, "-m", "unittest", "discover", "-s", "docs/api", "-p", "test_*.py"],
        [python, "scripts/generate-intent-states.py", "--check",
         *(["--verify-java"] if verify_java else [])],
    ]


def checks(scopes, target=None):
    python = sys.executable
    cargo = ["cargo"]
    target_args = ["--target", target] if target else []
    result = []
    if "source" in scopes:
        result.extend((False, command) for command in [
            [python, "scripts/test-preflight.py"],
            *source_checks(verify_java=True),
        ])
    if "native" in scopes:
        result.extend((False, command) for command in [
            [python, "scripts/test-package-release.py"],
            [python, "scripts/test-cargo-paths.py"],
            [*cargo, "check", "--locked", "--workspace", "--all-targets", *target_args],
            [*cargo, "test", "--locked", "--no-fail-fast", *target_args,
             "-p", "factory-core", "-p", "factory-protocol", "-p", "factory-platform",
             "-p", "factory-client-core", "-p", "factory-opencode",
             "-p", "factory-cli", "-p", "factory-gui", "--all-targets"],
            [*cargo, "test", "--locked", *target_args, "-p", "factory-runner",
             "--bin", "factory-runner", "--",
             *[arg for name in POSTGRES_RUNNER_TESTS for arg in ("--skip", name)]],
            [*cargo, "test", "--locked", *target_args, "-p", "factoryd", "--lib", "stateless_"],
            [*cargo, "test", "--locked", *target_args, "-p", "factoryd", "--bin", "factoryd", "factory_merger::tests"],
            ["node", "--test", "crates/factory-runner/tests/factory_handoff_tool.test.mjs"],
        ])
    if "android" in scopes:
        result.append((False, [python, "scripts/generate-intent-states.py", "--check", "--verify-java"]))
        result.append((True, ["./gradlew", "--no-daemon", ":app:testDebugUnitTest",
                              ":app:assembleDebug", ":app:lintDebug"]))
    return result


def check_environment():
    env = dict(os.environ)
    # Never accidentally use an operator's or a developer's real database.
    for key in ("DATABASE_URL", "TEST_DATABASE_URL", "FACTORY_TEST_DATABASE_URL",
                "FACTORY_TEST_POSTGRES_URL", "PGHOST", "PGPORT", "PGDATABASE",
                "PGUSER", "PGPASSWORD", "PGSERVICE", "PGSERVICEFILE"):
        env.pop(key, None)
    # Git hooks export repository-local variables. They must not redirect
    # Git fixture commands or isolated commit checks into the user's checkout.
    for key in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR",
                "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES"):
        env.pop(key, None)
    return env


def run_integration(source, env):
    # Only Python checks that do not start child processes. Each gets the
    # remaining budget, so a slow check cannot multiply the total timeout.
    deadline = time.monotonic() + INTEGRATION_TIMEOUT
    for command in source_checks():
        print(f"\nINTEGRATION VERIFY: {shlex.join(command)}", flush=True)
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            break
        try:
            result = subprocess.run(command, cwd=source, env=env, timeout=remaining)
        except subprocess.TimeoutExpired:
            break
        except OSError as error:
            print(f"INTEGRATION VERIFY ERROR: {error}", flush=True)
            return 2
        if time.monotonic() >= deadline:
            break
        if result.returncode:
            print(f"INTEGRATION VERIFY FAILED: check exited with {result.returncode}.", flush=True)
            return 1
    else:
        print("\nINTEGRATION VERIFY PASSED.", flush=True)
        return 0
    print(f"INTEGRATION VERIFY FAILED: exceeded {INTEGRATION_TIMEOUT}s.", flush=True)
    return 124


def run_checks(source, scopes, target, env):
    failed = []
    for android, command in checks(scopes, target):
        label = shlex.join(command)
        print(f"\nPREFLIGHT: {label}", flush=True)
        try:
            process = subprocess.Popen(command, cwd=source / "android" if android else source,
                                       env=env, stdout=subprocess.PIPE,
                                       stderr=subprocess.STDOUT, text=True,
                                       encoding="utf-8", errors="replace")
            lines = []
            for line in process.stdout:
                print(line, end="", flush=True)
                lines.append(line)
            code = process.wait()
            # A renamed Rust test filter must not silently turn a gate green.
            if code == 0 and command[:2] == ["cargo", "test"]:
                if not any(re.search(r"test result: ok\. [1-9]\d* passed;", line) for line in lines):
                    code = 1
                    print("PREFLIGHT ERROR: no Rust tests passed for this command.", flush=True)
        except OSError as error:
            code = 1
            print(f"PREFLIGHT ERROR: {error}", flush=True)
        if code:
            failed.append(label)
    if failed:
        print("\nPREFLIGHT FAILED:\n" + "\n".join(f"  {item}" for item in failed), flush=True)
        return 1
    print("\nPREFLIGHT PASSED (shared database-free checks; release packaging is separate).", flush=True)
    return 0


def git(*args):
    return subprocess.check_output(["git", "-C", str(ROOT), *args], text=True).strip()


def push_commits(lines):
    """Use the outgoing object IDs, not HEAD; deletions need no build."""
    commits = []
    for line in lines:
        local_ref, oid, remote_ref, remote_oid = line.split()
        if set(oid) == {"0"}:
            continue
        commit = git("rev-parse", "--verify", oid + "^{commit}")
        if commit not in commits:
            commits.append(commit)
    return commits


def check_commit(commit, scopes, target, env):
    commit = git("rev-parse", "--verify", commit + "^{commit}")
    env = dict(env)
    if "CARGO_TARGET_DIR" not in env:
        import json
        metadata = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--no-deps", "--format-version", "1"],
            cwd=ROOT, env=env, text=True))
        env["CARGO_TARGET_DIR"] = metadata["target_directory"]
    scratch = Path("/tmp/opencode") if Path("/tmp/opencode").is_dir() else None
    with tempfile.TemporaryDirectory(prefix="yoloforge-preflight-", dir=scratch) as raw:
        directory = Path(raw)
        archive = directory / "source.tar"
        # Python can open extended-length Windows paths that Git's --output rejects.
        with archive.open("wb") as output:
            subprocess.run(["git", "-C", str(ROOT), "archive", "--format=tar", commit],
                           stdout=output, check=True)
        source = directory / "source"
        source.mkdir()
        with tarfile.open(archive) as file:
            file.extractall(source, filter="data")
        print(f"PREFLIGHT COMMIT: {commit}", flush=True)
        return run_checks(source, scopes, target, env)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--commit", help="Check an immutable exported commit, ignoring checkout edits")
    mode.add_argument("--push", action="store_true", help="Read outgoing refs from Git's pre-push hook")
    mode.add_argument("--integration", action="store_true",
                      help="Run only the fast checks for an isolated Factory integration candidate")
    parser.add_argument("--scope", action="append", choices=SCOPES,
                        help="CI partition; default: all checks")
    parser.add_argument("--target", help="Native Rust target, as used by the CI matrix")
    args = parser.parse_args()
    if args.integration and (args.scope or args.target):
        parser.error("--integration cannot be combined with --scope or --target")
    scopes = args.scope or SCOPES
    env = check_environment()
    if args.integration:
        return run_integration(ROOT, env)
    if args.push:
        commits = push_commits(sys.stdin)
        return max((check_commit(commit, scopes, args.target, env) for commit in commits), default=0)
    if args.commit:
        return check_commit(args.commit, scopes, args.target, env)
    return run_checks(ROOT, scopes, args.target, env)


if __name__ == "__main__":
    raise SystemExit(main())
