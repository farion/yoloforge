#!/usr/bin/env python3
"""Bound deployment caches without touching workspaces, databases or histories."""

import argparse
import json
from pathlib import Path
import re
import shutil
import subprocess
import time


UPLOAD = re.compile(r"yoloforge-(server|runner)-v[0-9A-Za-z._-]+-linux-x86_64\.tar\.gz")
DOWNLOAD = re.compile(r"[0-9a-f]{64}-(server|runner)\.tar\.gz")
RELEASE = re.compile(r"(runner-)?[0-9A-Za-z._-]+-x86_64-[0-9a-f]{12}")


def expired_archives(root, now, days=7, keep=2, *, after_rollout=False):
    """Only known package archives; protect recent uploads and newest builds."""
    cutoff = now - days * 86400
    result = []
    incoming = root / "yoloforgeincoming"
    if incoming.is_dir() and not incoming.is_symlink():
        stages = sorted(
            (p for p in incoming.glob("local-build-*") if p.is_dir() and not p.is_symlink()),
            key=lambda p: p.stat().st_mtime,
            reverse=True,
        )
        for stage in stages[keep:]:
            result.extend(
                p
                for p in stage.iterdir()
                if not p.is_symlink()
                and p.is_file()
                and UPLOAD.fullmatch(p.name)
                and p.stat().st_mtime < cutoff
            )
    downloads = root / "yoloforge" / "downloads"
    if downloads.is_dir() and not downloads.is_symlink():
        for kind in ("server", "runner"):
            archives = sorted(
                (
                    p
                    for p in downloads.iterdir()
                    if not p.is_symlink()
                    and p.is_file()
                    and (match := DOWNLOAD.fullmatch(p.name))
                    and match[1] == kind
                ),
                key=lambda p: p.stat().st_mtime,
                reverse=True,
            )
            result.extend(
                p for p in archives[keep:] if after_rollout or p.stat().st_mtime < cutoff
            )
    return result


def obsolete_images(images, used, keep=2):
    """Docker lists newest first. Never remove any container's image."""
    protected = set(used)
    protected.update(image["ID"] for image in images[:keep])
    return [
        image["Repository"] + ":" + image["Tag"]
        for image in images[keep:]
        if image["ID"] not in protected and image["Tag"] != "<none>"
    ]


def obsolete_releases(root, now, protected, keep=3, *, after_rollout=False):
    """Keep the deployed paths and the newest rollback candidates of each kind."""
    directory = root / "yoloforge" / "releases"
    if not directory.is_dir() or directory.is_symlink():
        return []
    groups = {
        bool(match[1]): []
        for path in protected
        if path.parent == directory.resolve() and (match := RELEASE.fullmatch(path.name))
    }
    for path in directory.iterdir():
        match = RELEASE.fullmatch(path.name)
        if not match or path.is_symlink() or not path.is_dir():
            continue
        runner = bool(match[1])
        executable = path / ("factory-runner" if runner else "factoryd")
        if runner in groups and executable.is_file() and not executable.is_symlink():
            groups[runner].append((path.stat().st_mtime, path))
    return [
        path
        for entries in groups.values()
        for modified, path in sorted(entries, reverse=True)[keep:]
        if (after_rollout or modified < now - 86400) and path.resolve() not in protected
    ]


def docker_output(*args):
    return subprocess.check_output(["docker", *args], text=True, timeout=60)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path("/opt/localbox"))
    parser.add_argument("--archive-days", type=int, default=2)
    parser.add_argument("--active-release", type=Path, action="append", default=[])
    parser.add_argument("--after-rollout", action="store_true")
    parser.add_argument(
        "--apply", action="store_true", help="Delete expired cache entries; otherwise preview"
    )
    args = parser.parse_args()
    now = time.time()
    protected = {path.resolve(strict=True) for path in args.active_release}
    if args.after_rollout and not protected:
        parser.error("--after-rollout requires --active-release")
    archives = expired_archives(
        args.root, now, days=args.archive_days, after_rollout=args.after_rollout
    )
    releases = (
        obsolete_releases(args.root, now, protected, after_rollout=args.after_rollout)
        if protected
        else []
    )
    images = [
        json.loads(line)
        for line in docker_output(
            "image", "ls", "--no-trunc", "local/yoloforge-server", "--format", "{{json .}}"
        ).splitlines()
    ]
    containers = docker_output("ps", "-aq").split()
    used = (
        docker_output("inspect", "--format", "{{.Image}}", *containers).splitlines()
        if containers
        else []
    )
    images = obsolete_images(images, used)
    size = sum(p.stat().st_size for p in archives)
    print(
        json.dumps(
            {
                "apply": args.apply,
                "archive_count": len(archives),
                "archive_bytes": size,
                "obsolete_releases": [path.name for path in releases],
                "obsolete_images": images,
            }
        ),
        flush=True,
    )
    if not args.apply:
        return
    for path in archives:
        path.unlink(missing_ok=True)
        checksum = path.with_name(path.name + ".sha256")
        if checksum.is_file() and not checksum.is_symlink():
            checksum.unlink(missing_ok=True)
    for path in releases:
        shutil.rmtree(path)
    for image in images:
        # No --force: a newly created container remains protected by Docker.
        subprocess.run(["docker", "image", "rm", image], check=True, timeout=120)
    subprocess.run(
        [
            "docker",
            "builder",
            "prune",
            "--force",
            "--filter",
            "until=168h",
            "--keep-storage",
            "2GB",
        ],
        check=True,
        timeout=300,
    )


if __name__ == "__main__":
    main()
