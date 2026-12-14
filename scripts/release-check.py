#!/usr/bin/env python3
"""Verify an exact Git commit before tagging, without starting a test database."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import sys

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
    checks = [
        [sys.executable, str(ROOT / "scripts/preflight.py"), "--commit", commit],
    ]
    for check in checks:
        subprocess.run(check, cwd=ROOT, check=True)
    # A previous proof never authorizes a different commit.
    proof.write_text(json.dumps({"commit": commit, "complete": True, "checks": checks}, indent=2) + "\n")
    print("RELEASE GATE PASSED:", commit, flush=True)


if __name__ == "__main__":
    main()
