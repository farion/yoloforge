#!/usr/bin/env python3
"""Reuse exact-commit main CI packages, or let the release build them normally."""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from urllib.parse import urlencode

SPEC = importlib.util.spec_from_file_location(
    "verify_release", Path(__file__).with_name("verify-release.py")
)
verify_release = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(verify_release)

ARTIFACTS = {f"packages-{system}-{arch}" for system, arch in verify_release.PLATFORMS}


def gh(*arguments, timeout=60):
    return subprocess.run(
        ["gh", *arguments], check=True, capture_output=True, text=True, timeout=timeout
    ).stdout


def api(endpoint):
    return json.loads(gh("api", endpoint))


def trusted_run(run, repository, commit):
    return (
        run.get("head_sha") == commit
        and run.get("head_branch") == "main"
        and run.get("event") == "push"
        and run.get("status") == "completed"
        and run.get("conclusion") == "success"
        and run.get("path") == ".github/workflows/ci.yml"
        and (run.get("head_repository") or {}).get("full_name") == repository
    )


def complete_artifacts(artifacts):
    for name in ARTIFACTS:
        matches = [item for item in artifacts if item.get("name") == name]
        if len(matches) != 1 or matches[0].get("expired") is not False:
            return False
    return True


def reuse(repository, commit, version, directory):
    """All network/cache failures fall back, without leaving partial packages."""
    try:
        if not re.fullmatch(r"[0-9a-f]{40}", commit):
            raise ValueError("Expected the immutable checkout commit")
        query = urlencode(
            {
                "head_sha": commit,
                "branch": "main",
                "event": "push",
                "status": "success",
                "per_page": 20,
            }
        )
        runs = api(f"repos/{repository}/actions/workflows/ci.yml/runs?{query}")["workflow_runs"]
        run = next((item for item in runs if trusted_run(item, repository, commit)), None)
        if run is None:
            print("No successful main CI for the release commit; building native packages.")
            return False
        run_id = int(run["id"])
        # The native matrix has four artifacts; include every page rather than
        # assuming that GitHub's default first page contains all of them.
        artifacts = []
        page = 1
        while True:
            batch = api(
                f"repos/{repository}/actions/runs/{run_id}/artifacts?per_page=100&page={page}"
            )["artifacts"]
            artifacts.extend(batch)
            if len(batch) < 100:
                break
            page += 1
        if not complete_artifacts(artifacts):
            print("CI native artifacts are missing or expired; building native packages.")
            return False
        with tempfile.TemporaryDirectory(dir=os.environ.get("RUNNER_TEMP")) as raw:
            staging = Path(raw)
            for name in sorted(ARTIFACTS):
                gh(
                    "run",
                    "download",
                    str(run_id),
                    "--repo",
                    repository,
                    "--name",
                    name,
                    "--dir",
                    str(staging),
                    timeout=180,
                )
            verify_release.verify_assets(staging, verify_release.native_assets(version))
            shutil.copytree(staging, directory)
        print(f"Reusing verified native packages from main CI run {run_id} at {commit}.")
        return True
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        print(f"CI package reuse unavailable ({type(error).__name__}); building native packages.")
        return False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--directory", type=Path, required=True)
    args = parser.parse_args()
    reused = reuse(os.environ["GITHUB_REPOSITORY"], args.commit, args.version, args.directory)
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        output.write(f"reused={str(reused).lower()}\n")


if __name__ == "__main__":
    main()
