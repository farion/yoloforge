"""Runner-local release builds and immutable, checked artifact handoff."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

POLICY = "native-artifacts-v1"
PRODUCTS = {
    "server": ("factoryd", "factory-runner"),
    "local-runner": ("factory-runner", "factory-gui"),
    "windows-desktop": ("factory-runner", "factory-gui"),
}


def binaries(product):
    suffix = ".exe" if product == "windows-desktop" else ""
    return tuple(
        ("yoloforge-gui" if package == "factory-gui" else package) + suffix
        for package in PRODUCTS[product]
    )


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def cache_root(common, env):
    base = Path(env.get("FACTORY_PROJECT_CACHE") or common)
    if not base.is_absolute():
        raise ValueError("Release cache must be an absolute path")
    return base / "release-native"


def identity(product, env, source=None):
    if product == "server":
        image = env.get("YOLOFORGE_BUILD_IMAGE", "rust:1.98-bookworm")
        command = [
            "docker",
            "image",
            "inspect",
            "--format",
            "{{.Id}} {{.Os}}/{{.Architecture}}",
            image,
        ]
        result = subprocess.run(command, env=env, text=True, capture_output=True)
        if result.returncode or not result.stdout.strip().endswith(" linux/amd64"):
            subprocess.run(
                ["docker", "pull", "--platform", "linux/amd64", image],
                env=env,
                check=True,
                stdout=sys.stderr,
            )
            result = subprocess.run(command, env=env, text=True, capture_output=True, check=True)
        image_id, platform = result.stdout.strip().split()
        if platform != "linux/amd64":
            raise ValueError(f"Server build requires linux/amd64, not {platform}")
        return {"builder": image_id, "platform": platform}
    compiler = subprocess.check_output(["rustc", "-vV"], cwd=source, env=env, text=True)
    host = next(
        line.removeprefix("host: ") for line in compiler.splitlines() if line.startswith("host: ")
    )
    return {
        "builder": compiler,
        "target": host,
        "platform": os.uname().sysname + "/" + os.uname().machine,
        "flags": {
            key: value
            for key, value in env.items()
            if key in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "RUSTUP_TOOLCHAIN")
            or key.startswith(("CARGO_PROFILE_", "CARGO_TARGET_", "CARGO_BUILD_"))
            and key != "CARGO_TARGET_DIR"
        },
    }


def verify(receipt, commit, product):
    if (
        not isinstance(receipt, dict)
        or receipt.get("policy") != POLICY
        or receipt.get("commit") != commit
        or receipt.get("product") != product
        or not isinstance(receipt.get("files"), dict)
        or set(receipt.get("files", {})) != set(binaries(product))
    ):
        raise ValueError("Release artifact receipt does not match commit/product")
    if not isinstance(receipt.get("directory"), str):
        raise ValueError("Release artifact directory is missing")
    directory = Path(receipt["directory"])
    if not directory.is_absolute():
        raise ValueError("Release artifacts must have an absolute path")
    for name, expected in receipt["files"].items():
        path = directory / name
        if path.is_symlink() or not path.is_file() or digest(path) != expected:
            raise ValueError(f"Release artifact missing or changed: {path}")
    return directory


def build(source, common, commit, product, env):
    # Linux release runners: flock fences shared Cargo output and artifact
    # publication across concurrent releases. No daemon or test DB is needed.
    import fcntl

    if product == "windows-desktop":
        import release_windows

        return release_windows.build(source, common, commit, env)

    builder = identity(product, env, source)
    key = hashlib.sha256(
        json.dumps([POLICY, product, builder], sort_keys=True).encode()
    ).hexdigest()
    cache = cache_root(common, env) / key
    cache.mkdir(parents=True, exist_ok=True)
    with (cache / "build.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        destination = cache / "artifacts" / commit
        receipt_path = destination / "receipt.json"
        if receipt_path.is_file():
            try:
                receipt = json.loads(receipt_path.read_text())
                verify(receipt, commit, product)
                return receipt
            except (ValueError, OSError):
                # Broken output is rebuilt, never handed to packaging.
                pass
        cargo = cache / "cargo"
        target = cache / "target"
        cargo.mkdir(exist_ok=True)
        target.mkdir(exist_ok=True)
        command = ["cargo", "build", "--locked", "--release"]
        for package in PRODUCTS[product]:
            command.extend(["-p", package])
        if product == "server":
            # Use the resolved immutable image ID both for the cache key and
            # execution; a changed mutable tag cannot mix toolchains.
            command = [
                "docker",
                "run",
                "--rm",
                "--platform",
                "linux/amd64",
                "--user",
                f"{os.getuid()}:{os.getgid()}",
                "-e",
                "HOME=/cargo",
                "-e",
                "CARGO_HOME=/cargo",
                "-e",
                "CARGO_TARGET_DIR=/build",
                "-e",
                "CARGO_INCREMENTAL=0",
                "-v",
                f"{source}:/src:ro",
                "-v",
                f"{cargo}:/cargo",
                "-v",
                f"{target}:/build",
                "-w",
                "/src",
                builder["builder"],
                *command,
            ]
            build_env = env
        else:
            # Keep the host Runner distinct from the deployment container:
            # their ABI and architecture need not match.
            build_env = dict(env, CARGO_TARGET_DIR=str(target), CARGO_INCREMENTAL="0")
            # Desktop deployment uses the newly built sibling runner, never a
            # runtime bundle inherited from an unrelated packaging invocation.
            build_env.pop("YOLOFORGE_BUNDLE_DIR", None)
            command.extend(["--target", builder["target"]])
        # Git archives retain old commit timestamps. A shared target directory
        # must not mistake an older/different snapshot for unchanged source.
        # Refresh only the exported copy, never the user's checkout.
        for path in source.rglob("*"):
            if path.is_file() and not path.is_symlink():
                os.utime(path, None)
        subprocess.run(command, cwd=source, env=build_env, check=True, stdout=sys.stderr)
        destination.parent.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="publish-", dir=destination.parent) as raw:
            staged = Path(raw)
            output = (
                target / "release"
                if product == "server"
                else target / builder["target"] / "release"
            )
            for name in binaries(product):
                shutil.copy2(output / name, staged / name)
            receipt = {
                "policy": POLICY,
                "commit": commit,
                "product": product,
                "builder": builder,
                "directory": str(destination),
                "files": {name: digest(staged / name) for name in binaries(product)},
            }
            # Replacing a broken, known artifact set is safe under the lock.
            destination.mkdir(exist_ok=True)
            receipt_path.unlink(missing_ok=True)
            for name in binaries(product):
                os.replace(staged / name, destination / name)
            (staged / "receipt.json").write_text(json.dumps(receipt))
            os.replace(staged / "receipt.json", receipt_path)
        return receipt


def main():
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--source",
        type=Path,
        required=True,
        help="Disposable exported source directory, not the working checkout",
    )
    parser.add_argument("--common", type=Path, required=True)
    args = parser.parse_args()
    tree = hashlib.sha256()
    for path in sorted(args.source.rglob("*")):
        relative = str(path.relative_to(args.source)).encode()
        if path.is_symlink():
            tree.update(b"link\0" + relative + b"\0" + os.readlink(path).encode() + b"\0")
        elif path.is_file():
            tree.update(b"file\0" + relative + b"\0")
            tree.update(str(path.stat().st_mode & 0o777).encode() + b"\0")
            tree.update(bytes.fromhex(digest(path)))
    receipt = build(args.source, args.common, tree.hexdigest(), "server", dict(os.environ))
    print(verify(receipt, tree.hexdigest(), "server"))


if __name__ == "__main__":
    main()
