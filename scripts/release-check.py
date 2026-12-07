#!/usr/bin/env python3
"""Verify an exact Git commit before tagging, without starting a test database."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def git(*args):
    return subprocess.check_output(["git", "-C", str(ROOT), *args], text=True).strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--commit", default="HEAD")
    parser.add_argument("--require", action="store_true", help="Require a successful gate for this exact commit")
    args = parser.parse_args()
    commit = git("rev-parse", "--verify", args.commit + "^{commit}")
    common = Path(git("rev-parse", "--path-format=absolute", "--git-common-dir"))
    proof = common / "yoloforge-release-check.json"
    if args.require:
        evidence = json.loads(proof.read_text())
        if evidence.get("commit") != commit or evidence.get("complete") is not True:
            raise SystemExit("Release gate has not passed for " + commit)
        print("Release gate verified:", commit)
        return
    proof.unlink(missing_ok=True)
    scratch = Path("/tmp/opencode")
    scratch.mkdir(exist_ok=True)
    env = dict(os.environ)
    for key in ["DATABASE_URL", "FACTORY_TEST_DATABASE_URL", "FACTORY_TEST_POSTGRES_URL"]:
        env.pop(key, None)
    env["TMPDIR"] = str(scratch)
    # Share compiled dependencies, but never read source from a mutable checkout.
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"], cwd=ROOT, env=env))
    env["CARGO_TARGET_DIR"] = metadata["target_directory"]
    checks = [
        ["python3", "docs/api/generate.py", "--check"],
        ["python3", "-m", "unittest", "discover", "-s", "docs/api", "-p", "test_*.py"],
        ["python3", "scripts/generate-intent-states.py", "--check", "--verify-java"],
        ["python3", "scripts/test-package-release.py"],
        ["cargo", "check", "--locked", "--workspace", "--all-targets"],
        ["cargo", "test", "--locked", "-p", "factory-core", "--lib", "intent_state::tests"],
        ["cargo", "test", "--locked", "-p", "factory-protocol", "--lib"],
        ["cargo", "test", "--locked", "-p", "factory-runner", "--bin", "factory-runner", "agent::tests::"],
        ["cargo", "test", "--locked", "-p", "factoryd", "--lib", "stateless_review_status"],
        ["cargo", "test", "--locked", "-p", "factoryd", "--lib", "stateless_execution_recovery"],
        ["cargo", "test", "--locked", "-p", "factoryd", "--lib", "store::main_delivery::tests::"],
        ["cargo", "test", "--locked", "-p", "factory-gui", "--bin", "yoloforge-gui", "project_sync_view::tests::"],
        ["cargo", "test", "--locked", "-p", "factory-gui", "--bin", "yoloforge-gui", "project_merger_view::tests::"],
        ["cargo", "test", "--locked", "-p", "factory-gui", "--bin", "yoloforge-gui", "reviewer_queue_start_and_recovery"],
        ["cargo", "test", "--locked", "-p", "factory-gui", "--bin", "yoloforge-gui", "factory_handoff_control_never_asks"],
        ["cargo", "test", "--locked", "-p", "factory-gui", "--bin", "yoloforge-gui", "concrete_execution_action_is_also_used"],
        ["cargo", "test", "--locked", "-p", "factory-gui", "--bin", "yoloforge-gui", "running_session_accepts_multiple_native_followups"],
        ["cargo", "build", "--locked", "--release", "-p", "factoryd", "-p", "factory-runner", "-p", "factory-gui"],
        ["./gradlew", "--no-daemon", ":app:testDebugUnitTest", ":app:assembleDebug", ":app:lintDebug"],
    ]
    with tempfile.TemporaryDirectory(prefix="yoloforge-release-check-", dir=scratch) as raw:
        source = Path(raw)
        archive = subprocess.Popen(["git", "-C", str(ROOT), "archive", commit], stdout=subprocess.PIPE)
        try:
            subprocess.run(["tar", "-x", "-C", str(source)], stdin=archive.stdout, check=True)
        finally:
            archive.stdout.close()
        if archive.wait() != 0:
            raise SystemExit("Cannot export release source")
        for check in checks:
            print("RELEASE GATE:", " ".join(check), flush=True)
            subprocess.run(check, cwd=source / "android" if check[0] == "./gradlew" else source,
                           env=env, check=True)
    # A previous proof never authorizes a different commit.
    proof.write_text(json.dumps({"commit": commit, "complete": True, "checks": checks}, indent=2) + "\n")
    print("RELEASE GATE PASSED:", commit, flush=True)


if __name__ == "__main__":
    main()
