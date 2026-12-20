#!/usr/bin/env python3
"""Verify an exact Git commit before tagging, without starting a test database."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

import preflight

ROOT = Path(__file__).resolve().parents[1]
POLICY = "full-preflight-and-native-build-v1"


def git(*args):
    return subprocess.check_output(["git", "-C", str(ROOT), *args], text=True).strip()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--commit", default="HEAD")
    parser.add_argument("--require", action="store_true", help="Require a successful gate for this exact commit")
    parser.add_argument("--scope", action="append", choices=preflight.SCOPES,
                        help="Verify only the selected deployment scopes")
    args = parser.parse_args()
    commit = git("rev-parse", "--verify", args.commit + "^{commit}")
    common = Path(git("rev-parse", "--path-format=absolute", "--git-common-dir"))
    proof = common / "yoloforge-release-check.json"
    scopes = tuple(scope for scope in preflight.SCOPES if scope in (args.scope or preflight.SCOPES))
    if args.require:
        evidence = json.loads(proof.read_text()) if proof.is_file() else {}
        if (evidence.get("commit") != commit or evidence.get("policy") != POLICY
                or evidence.get("complete") is not True
                or not set(scopes).issubset(evidence.get("scopes", preflight.SCOPES))):
            raise SystemExit("Release gate has not passed for " + commit)
        print("Release gate verified:", commit)
        return
    proof.unlink(missing_ok=True)
    status = preflight.check_commit(commit, scopes, None, preflight.check_environment(),
                                    release_build=True)
    if status:
        sys.exit(status)
    # A previous proof never authorizes a different commit.
    proof.write_text(json.dumps({"commit": commit, "policy": POLICY, "complete": True,
                                "scopes": scopes}, indent=2) + "\n")
    print("RELEASE GATE PASSED:", commit, flush=True)


if __name__ == "__main__":
    main()
