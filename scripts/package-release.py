#!/usr/bin/env python3
"""Package independently installable YoloForge components; never include runtime state."""
import argparse
import hashlib
import plistlib
from pathlib import Path
from cargo_paths import profile_dir
import shutil
import tarfile
import tempfile
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kind", choices=["server", "runner", "gui"], required=True)
    parser.add_argument("--os", choices=["linux", "macos", "windows"], required=True)
    parser.add_argument("--arch", choices=["x86_64", "aarch64"], required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--binaries", type=Path)
    parser.add_argument("--output", type=Path, default=ROOT / "dist")
    args = parser.parse_args()
    if args.binaries is None:
        args.binaries = profile_dir("release")
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    if args.version != "v" + version:
        parser.error("Tag and Cargo version differ")
    if args.kind == "server" and args.os != "linux":
        parser.error("The server package requires Linux")
    if args.os == "windows" and args.arch != "x86_64":
        parser.error("Windows packages currently support x86_64")
    binary = {"server": "factoryd", "runner": "factory-runner", "gui": "yoloforge-gui"}[args.kind]
    if args.os == "windows":
        binary += ".exe"
    name = f"yoloforge-{args.kind}-{args.version}-{args.os}-{args.arch}"
    args.output.mkdir(parents=True, exist_ok=True)
    archive = args.output / (name + (".zip" if args.os == "windows" else ".tar.gz"))
    if archive.exists():
        parser.error("Archive already exists; use a fresh output directory")
    with tempfile.TemporaryDirectory(prefix="yoloforge-package-") as temp:
        package = Path(temp) / name
        package.mkdir()
        binary_dir = package
        if args.os == "macos" and args.kind == "gui":
            contents = package / "YoloForge.app" / "Contents"
            binary_dir = contents / "MacOS"
            binary_dir.mkdir(parents=True)
            (contents / "Resources").mkdir()
            # Generated from the canonical transparent logo in assets/icons.
            shutil.copy2(ROOT / "deploy/yoloforge.icns", contents / "Resources/YoloForge.icns")
            with (contents / "Info.plist").open("wb") as file:
                plistlib.dump({
                    "CFBundleExecutable": binary,
                    "CFBundleIdentifier": "de.yoloforge.desktop",
                    "CFBundleName": "YoloForge",
                    "CFBundleIconFile": "YoloForge",
                    "CFBundleShortVersionString": version.split("-")[0],
                    "CFBundleVersion": version.split("-")[0],
                    "CFBundlePackageType": "APPL",
                    "NSHighResolutionCapable": True,
                }, file)
        shutil.copy2(args.binaries / binary, binary_dir / binary)
        executables = {binary_dir / binary}
        shutil.copy2(ROOT / "LICENSE", package / "LICENSE")
        if args.kind in ("server", "runner", "gui"):
            shutil.copytree(ROOT / "crates/factory-opencode/caveman", package / "token-saving-licenses")
        if args.kind == "server":
            shutil.copy2(ROOT / "scripts/install-rtk.py", package / "install-rtk.py")
            shutil.copy2(ROOT / "crates/factory-opencode/rtk-distribution.json", package / "rtk-distribution.json")
            for source in ("deploy/package/Dockerfile", "deploy/package/compose.yaml", "scripts/factory-backup.py", "scripts/migrate-factory-store.py", "scripts/cleanup-deployment-cache.py", "deploy/install-opencode.sh"):
                shutil.copy2(ROOT / source, package / Path(source).name)
            executables.update(package / name for name in ("factory-backup.py", "migrate-factory-store.py", "install-opencode.sh"))
            shutil.copytree(ROOT / "docs", package / "docs")
            (package / "README.md").write_text(
                f"# YoloForge server {args.version}\n\n"
                "Contains the Linux Factory server and its Compose deployment. The Merger runs inside Factory.\n"
                "No Rust compiler or Git checkout is needed on the server.\n\n"
                f"Set YOLOFORGE_VERSION={args.version} and FACTORY_BOOTSTRAP_FILE to the private token file.\n"
                "Use a stable Compose project name across upgrades:\n\n"
                "    docker compose -p yoloforge up -d --build\n\n"
                "See docs/deployment.md for ownership, backup and upgrade instructions.\n",
                encoding="utf-8")
        elif args.kind == "gui":
            # Windows does not have a system libvips package. Stage the reviewed
            # dynamic distribution with install-image-runtime.py before packaging.
            if args.os == "windows":
                runtime = args.binaries / "vips"
                if not all((runtime / "bin" / tool).is_file() for tool in ("vips.exe", "vipsheader.exe")):
                    parser.error("Missing libvips runtime; run scripts/install-image-runtime.py <binaries>/vips")
                shutil.copytree(runtime, binary_dir / "vips")
            shutil.copy2(ROOT / "docs/image-viewer.md", package / "IMAGE-VIEWER.md")
            shutil.copy2(ROOT / "deploy/OPENCODE-LICENSE", package / "OPENCODE-LICENSE")
            shutil.copy2(ROOT / "docs/gui.md", package / "README.md")
            if args.os == "linux":
                shutil.copy2(ROOT / "deploy/yoloforge.desktop", package / "yoloforge.desktop")
                shutil.copy2(ROOT / "deploy/yoloforge.svg", package / "yoloforge.svg")
                shutil.copy2(ROOT / "deploy/yoloforge.png", package / "yoloforge.png")
        else:
            shutil.copy2(ROOT / "docs/runner-installation.md", package / "README.md")
            if args.os == "linux":
                for source in ("deploy/factory-runner@.service", "deploy/runner.env.example"):
                    shutil.copy2(ROOT / source, package / Path(source).name)
        if args.os == "windows":
            with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED) as output:
                for path in sorted(package.rglob("*")):
                    if path.is_file():
                        output.write(path, path.relative_to(package.parent))
        else:
            executable_names = {path.relative_to(package.parent).as_posix() for path in executables}

            def archive_mode(info):
                # Package permissions must not depend on the build host (notably Windows).
                info.mode = 0o755 if info.isdir() or info.name in executable_names else 0o644
                return info

            with tarfile.open(archive, "x:gz") as output:
                output.add(package, arcname=name, filter=archive_mode)
    with archive.open("rb") as file:
        digest = hashlib.file_digest(file, "sha256").hexdigest()
    archive.with_name(archive.name + ".sha256").write_text(f"{digest}  {archive.name}\n", encoding="ascii")
    print(archive)


if __name__ == "__main__":
    main()
