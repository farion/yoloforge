#!/usr/bin/env python3
"""Bound deployment caches without touching workspaces, databases or histories."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import time


UPLOAD = re.compile(r"yoloforge-(server|runner)-v[0-9A-Za-z._-]+-linux-x86_64\.tar\.gz")
DOWNLOAD = re.compile(r"[0-9a-f]{64}-(server|runner)\.tar\.gz")


def expired_archives(root, now, days=7, keep=2):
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
            result.extend(p for p in archives[keep:] if p.stat().st_mtime < cutoff)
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


def docker_output(*args):
    return subprocess.check_output(["docker", *args], text=True, timeout=60)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path("/opt/localbox"))
    parser.add_argument(
        "--apply", action="store_true", help="Delete expired cache entries; otherwise preview"
    )
    args = parser.parse_args()
    archives = expired_archives(args.root, time.time())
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
                "obsolete_images": images,
            }
        ),
        flush=True,
    )
    if not args.apply:
        return
    for path in archives:
        path.unlink()
        checksum = path.with_name(path.name + ".sha256")
        if checksum.is_file() and not checksum.is_symlink():
            checksum.unlink()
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
