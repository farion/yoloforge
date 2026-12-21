"""Runner-local release builds and immutable, checked artifact handoff."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

POLICY = "native-artifacts-v1"
PRODUCTS = {"server": ("factoryd", "factory-runner"), "local-runner": ("factory-runner",)}


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def cache_root(common, env):
    base = Path(env.get("FACTORY_PROJECT_CACHE") or common)
    if not base.is_absolute():
        raise ValueError("Release cache must be an absolute path")
    return base / "release-native"


def identity(product, env):
    if product == "server":
        image = env.get("YOLOFORGE_BUILD_IMAGE", "rust:1.98-bookworm")
        command = ["docker", "image", "inspect", "--format", "{{.Id}}", image]
        result = subprocess.run(command, env=env, text=True, capture_output=True)
        if result.returncode:
            subprocess.run(["docker", "pull", "--platform", "linux/amd64", image],
                           env=env, check=True)
            result = subprocess.run(command, env=env, text=True, capture_output=True, check=True)
        return {"builder": result.stdout.strip(), "platform": "linux/amd64"}
    return {
        "builder": subprocess.check_output(["rustc", "-vV"], env=env, text=True),
        "platform": os.uname().sysname + "/" + os.uname().machine,
    }


def verify(receipt, commit, product):
    if (receipt.get("policy") != POLICY or receipt.get("commit") != commit
            or receipt.get("product") != product
            or set(receipt.get("files", {})) != set(PRODUCTS[product])):
        raise ValueError("Release artifact receipt does not match commit/product")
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
    builder = identity(product, env)
    key = hashlib.sha256(json.dumps([POLICY, product, builder], sort_keys=True).encode()).hexdigest()
    cache = cache_root(common, env) / key
    cache.mkdir(parents=True, exist_ok=True)
    with (cache / "build.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        destination = cache / "artifacts" / commit
        receipt_path = destination / "receipt.json"
        if receipt_path.is_file():
            receipt = json.loads(receipt_path.read_text())
            try:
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
                "docker", "run", "--rm", "--platform", "linux/amd64",
                "--user", f"{os.getuid()}:{os.getgid()}",
                "-e", "HOME=/cargo", "-e", "CARGO_HOME=/cargo",
                "-e", "CARGO_TARGET_DIR=/build", "-e", "CARGO_INCREMENTAL=0",
                "-v", f"{source}:/src:ro", "-v", f"{cargo}:/cargo",
                "-v", f"{target}:/build", "-w", "/src", builder["builder"], *command,
            ]
            build_env = env
        else:
            # Keep the host Runner distinct from the deployment container:
            # their ABI and architecture need not match.
            build_env = dict(env, CARGO_TARGET_DIR=str(target), CARGO_INCREMENTAL="0")
        subprocess.run(command, cwd=source, env=build_env, check=True)
        destination.parent.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="publish-", dir=destination.parent) as raw:
            staged = Path(raw)
            for name in PRODUCTS[product]:
                shutil.copy2(target / "release" / name, staged / name)
            receipt = {
                "policy": POLICY, "commit": commit, "product": product,
                "builder": builder, "directory": str(destination),
                "files": {name: digest(staged / name) for name in PRODUCTS[product]},
            }
            # Replacing a broken, known artifact set is safe under the lock.
            destination.mkdir(exist_ok=True)
            receipt_path.unlink(missing_ok=True)
            for name in PRODUCTS[product]:
                os.replace(staged / name, destination / name)
            (staged / "receipt.json").write_text(json.dumps(receipt))
            os.replace(staged / "receipt.json", receipt_path)
        return receipt
