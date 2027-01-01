"""Native Windows desktop release over the Laptop's existing `ssh win` connection."""

import base64
import gzip
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

import release_native as native

HOST = "win"
SSH_OPTIONS = [
    "-o",
    "BatchMode=yes",
    "-o",
    "ConnectTimeout=10",
    "-o",
    "ServerAliveInterval=15",
    "-o",
    "ServerAliveCountMax=3",
]
SSH = ["ssh", "-T", *SSH_OPTIONS, HOST]
SCRIPT = Path(__file__).with_name("release-windows.ps1")
PRODUCT = "windows-desktop"


def quote(value):
    return "'" + str(value).replace("'", "''") + "'"


def powershell_command(source, arguments=""):
    # Windows' SSH shell can leave native stdin open after forwarding input.
    # EncodedCommand avoids waiting for that EOF; gzip keeps the command below
    # Windows' command-line limit without a temporary script upload.
    payload = base64.b64encode(gzip.compress(source.encode("utf-8"), mtime=0)).decode("ascii")
    command = (
        "$ProgressPreference='SilentlyContinue'; $ErrorActionPreference='Stop'; "
        "$stream=[IO.Compression.GZipStream]::new("
        f"[IO.MemoryStream]::new([Convert]::FromBase64String('{payload}')),"
        "[IO.Compression.CompressionMode]::Decompress); "
        "$reader=[IO.StreamReader]::new($stream,[Text.Encoding]::UTF8); "
        "try {$program=$reader.ReadToEnd()} finally {$reader.Dispose()}; "
        "& ([ScriptBlock]::Create($program)) " + arguments
    )
    encoded = base64.b64encode(command.encode("utf-16le")).decode("ascii")
    result = "powershell.exe -NoProfile -NonInteractive -EncodedCommand " + encoded
    if len(result) > 30000:
        raise ValueError("Windows release command exceeds the native command-line limit")
    return result


def remote(mode, **parameters):
    arguments = "-Mode " + quote(mode)
    for key, value in parameters.items():
        arguments += " -" + key + " " + quote(value)
    result = subprocess.run(
        [*SSH, powershell_command(SCRIPT.read_text(), arguments)],
        stdin=subprocess.DEVNULL,
        text=True,
        stdout=subprocess.PIPE,
        check=True,
        timeout={"Check": 45, "Prepare": 60, "Build": 3600, "Install": 660}[mode],
    )
    return json.loads(result.stdout)


def check():
    return remote("Check")


def build(source, common, commit, env):
    # Native Git transports only the exact commit into a dedicated bare repo.
    # No archive/bundle synchronization and no writes to the personal checkout.
    import fcntl

    cache = native.cache_root(common, env) / PRODUCT
    cache.mkdir(parents=True, exist_ok=True)
    with (cache / "build.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        destination = cache / "artifacts" / commit
        prepared = remote("Prepare")
        repository = prepared["repository"].replace("\\", "/")
        subprocess.run(
            [
                "git",
                "--git-dir=" + str(common),
                "push",
                f"{HOST}:{repository}",
                f"{commit}:refs/heads/releases/{commit}",
            ],
            env=dict(env, GIT_SSH_COMMAND="ssh " + " ".join(SSH_OPTIONS)),
            check=True,
            stdout=sys.stderr,
            timeout=600,
        )
        built = remote("Build", Commit=commit)
        if built["commit"] != commit or set(built["files"]) != set(native.binaries(PRODUCT)):
            raise ValueError("Windows build returned a different commit/product")
        destination.parent.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="publish-", dir=destination.parent) as raw:
            staged = Path(raw)
            for name in native.binaries(PRODUCT):
                remote_path = built["directory"].replace("\\", "/") + "/" + name
                subprocess.run(
                    [
                        "scp",
                        *SSH_OPTIONS,
                        f"{HOST}:{remote_path}",
                        str(staged / name),
                    ],
                    check=True,
                    stdout=sys.stderr,
                    timeout=600,
                )
            receipt = {
                "policy": native.POLICY,
                "commit": commit,
                "product": PRODUCT,
                "builder": built["builder"],
                "directory": str(staged),
                "remote_directory": built["directory"],
                "files": built["files"],
            }
            native.verify(receipt, commit, PRODUCT)
            destination.mkdir(exist_ok=True)
            proof = destination / "receipt.json"
            proof.unlink(missing_ok=True)
            for name in native.binaries(PRODUCT):
                os.replace(staged / name, destination / name)
            receipt["directory"] = str(destination)
            (staged / "receipt.json").write_text(json.dumps(receipt))
            os.replace(staged / "receipt.json", proof)
        return receipt


def install(directory, commit):
    receipt = json.loads((directory / "receipt.json").read_text())
    if native.verify(receipt, commit, PRODUCT) != directory:
        raise ValueError("Windows artifact directory differs from its receipt")
    expected = base64.b64encode(json.dumps(receipt["files"]).encode()).decode("ascii")
    result = remote(
        "Install",
        Commit=commit,
        Artifacts=receipt["remote_directory"],
        Expected=expected,
    )
    if result.get("installed") != commit:
        raise ValueError("Windows desktop update did not finish")
    print("Windows Runner und GUI aktualisiert:", commit)


def main():
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--binaries", type=Path)
    parser.add_argument("--commit")
    args = parser.parse_args()
    if args.check:
        check()
        print("Windows-Release-Ziel über ssh win erreichbar.")
    elif args.binaries and args.commit:
        install(args.binaries, args.commit)
    else:
        parser.error("Use --check or --binaries DIRECTORY --commit COMMIT")


if __name__ == "__main__":
    main()
