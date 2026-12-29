#!/usr/bin/env python3
"""Run packaged native CLIs in isolation; never starts services or GUI windows."""
import argparse
import os
from pathlib import Path
import subprocess
import struct
import tarfile
import tempfile
import zipfile


def check_windows_icon(binary):
    """Read PE resource directory types without executing or loading the image."""
    data = binary.read_bytes()
    if data[:2] != b"MZ":
        raise ValueError(f"Not a Windows executable: {binary.name}")
    pe = struct.unpack_from("<I", data, 0x3c)[0]
    if data[pe:pe + 4] != b"PE\0\0":
        raise ValueError(f"Invalid PE header: {binary.name}")
    sections = struct.unpack_from("<H", data, pe + 6)[0]
    optional_size = struct.unpack_from("<H", data, pe + 20)[0]
    optional = pe + 24
    magic = struct.unpack_from("<H", data, optional)[0]
    if magic not in (0x10b, 0x20b):
        raise ValueError(f"Unsupported PE optional header: {binary.name}")
    directories = optional + (112 if magic == 0x20b else 96)
    resource_rva = struct.unpack_from("<I", data, directories + 16)[0]
    for index in range(sections):
        section = optional + optional_size + index * 40
        virtual_size, address, raw_size, raw = struct.unpack_from("<IIII", data, section + 8)
        if address <= resource_rva < address + max(virtual_size, raw_size):
            root = raw + resource_rva - address
            named, ids = struct.unpack_from("<HH", data, root + 12)
            types = {struct.unpack_from("<I", data, root + 16 + entry * 8)[0]
                     for entry in range(named + ids)}
            if {3, 14}.issubset(types):  # RT_ICON and RT_GROUP_ICON
                return
            break
    raise ValueError(f"Missing embedded application icon: {binary.name}")


def check_archive(archive):
    with tempfile.TemporaryDirectory(prefix="yoloforge-native-package-") as directory:
        root = Path(directory)
        if archive.suffix == ".zip":
            with zipfile.ZipFile(archive) as contents:
                contents.extractall(root)
        else:
            with tarfile.open(archive) as contents:
                contents.extractall(root, filter="data")
        package, = root.iterdir()
        binaries = sorted(
            path for path in package.rglob("*")
            if path.is_file() and path.name in {
                "factoryd", "factoryd.exe", "factory-runner", "factory-runner.exe",
                "opencode", "opencode.exe",
                "yoloforge-gui", "yoloforge-gui.exe",
            }
        )
        if not binaries:
            raise ValueError(f"No native binaries in {archive.name}")
        for binary in binaries:
            if binary.suffix == ".exe" and binary.stem != "opencode":
                check_windows_icon(binary)
            # Absolute executable path and a fresh cwd: no sibling build assets.
            subprocess.run([str(binary), "--version"], cwd=root, check=True, timeout=30)
            if binary.stem == "yoloforge-gui":
                if binary.suffix == ".exe":
                    tools = binary.parent / "vips" / "bin"
                    for tool in ("vips.exe", "vipsheader.exe"):
                        subprocess.run([str(tools / tool), "--version"], cwd=root,
                                       check=True, timeout=30)
                    # Check the GUI alone, without the ZIP's optional external runtime.
                    binary = binary.rename(root / binary.name)
                if len(binaries) != 1:
                    raise ValueError("Desktop package must not contain companion executables")
                env = os.environ.copy()
                env.pop("YOLOFORGE_VIPS_HOME", None)
                subprocess.run([str(binary), "--verify-local-runtime", str(root / "runtime")],
                               cwd=root, env=env, check=True, timeout=90)
        print(f"PASS {archive.name}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, required=True)
    args = parser.parse_args()
    archives = sorted(
        path for path in args.directory.iterdir()
        if path.name.endswith((".tar.gz", ".zip"))
    )
    if not archives:
        parser.error("No native package archives found")
    for archive in archives:
        check_archive(archive)


if __name__ == "__main__":
    main()
