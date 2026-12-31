#!/usr/bin/env python3
"""Stateless package contract tests; never starts a GUI, Factory or runner."""

import hashlib
import importlib.util
from pathlib import Path
import plistlib
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import unittest
from unittest import mock
import zipfile

ROOT = Path(__file__).resolve().parents[1]
VERSION = "v" + tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
SPEC = importlib.util.spec_from_file_location("verify_release", ROOT / "scripts/verify-release.py")
VERIFY = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(VERIFY)
NATIVE_SPEC = importlib.util.spec_from_file_location(
    "native_packages", ROOT / "scripts/test-native-packages.py"
)
NATIVE = importlib.util.module_from_spec(NATIVE_SPEC)
NATIVE_SPEC.loader.exec_module(NATIVE)


class Packages(unittest.TestCase):
    def test_package_contents_and_complete_release(self):
        with tempfile.TemporaryDirectory(prefix="yoloforge-packages-") as directory:
            root = Path(directory)
            binaries = root / "binaries"
            binaries.mkdir()
            for name in ("factoryd", "factory-runner", "yoloforge-gui", "opencode"):
                for suffix in ("", ".exe"):
                    path = binaries / (name + suffix)
                    path.write_bytes(b"binary fixture")
                    # Unix packages set executable bits regardless of staging permissions.
                    path.chmod(0o644)
            output = root / "dist"
            for os, arch in VERIFY.PLATFORMS:
                kinds = ["gui", "runner", "server"] if os == "linux" else ["gui", "runner"]
                for kind in kinds:
                    subprocess.run(
                        [
                            sys.executable,
                            str(ROOT / "scripts/package-release.py"),
                            "--kind",
                            kind,
                            "--os",
                            os,
                            "--arch",
                            arch,
                            "--version",
                            VERSION,
                            "--binaries",
                            str(binaries),
                            "--output",
                            str(output),
                        ],
                        check=True,
                        capture_output=True,
                    )
                    name = f"yoloforge-{kind}-{VERSION}-{os}-{arch}"
                    archive = output / (name + (".zip" if os == "windows" else ".tar.gz"))
                    with archive.open("rb") as file:
                        digest = hashlib.file_digest(file, "sha256").hexdigest()
                    self.assertEqual(
                        archive.with_name(archive.name + ".sha256").read_text(),
                        f"{digest}  {archive.name}\n",
                    )
                    if os == "windows":
                        with zipfile.ZipFile(archive) as contents:
                            names = contents.namelist()
                    else:
                        with tarfile.open(archive) as contents:
                            names = contents.getnames()
                            if os == "macos" and kind == "gui":
                                info = plistlib.loads(
                                    contents.extractfile(
                                        name + "/YoloForge.app/Contents/Info.plist"
                                    ).read()
                                )
                                self.assertEqual(info["CFBundleExecutable"], "yoloforge-gui")
                                self.assertEqual(info["CFBundleIconFile"], "YoloForge")
                                icon = contents.extractfile(
                                    name + "/YoloForge.app/Contents/Resources/YoloForge.icns"
                                ).read()
                                self.assertEqual(icon[:4], b"icns")
                            binary_path = name + (
                                "/YoloForge.app/Contents/MacOS/"
                                if os == "macos" and kind == "gui"
                                else "/"
                            )
                            filenames = {
                                "gui": ("yoloforge-gui",),
                                "runner": ("factory-runner",),
                                "server": ("factoryd",),
                            }[kind]
                            for filename in filenames:
                                self.assertTrue(
                                    contents.getmember(binary_path + filename).mode & 0o111
                                )
                    names = {entry.removeprefix(name + "/") for entry in names}
                    self.assertFalse(
                        any(entry.endswith((".sqlite3", ".token", ".log")) for entry in names)
                    )
                    if kind == "gui":
                        prefix = "YoloForge.app/Contents/MacOS/" if os == "macos" else ""
                        suffix = ".exe" if os == "windows" else ""
                        self.assertIn(prefix + "yoloforge-gui" + suffix, names)
                        for filename in ("factoryd", "factory-runner", "opencode"):
                            self.assertNotIn(prefix + filename + suffix, names)
                        self.assertIn("OPENCODE-LICENSE", names)
                        self.assertIn("IMAGE-VIEWER.md", names)
                        self.assertFalse(any(name.startswith("vips/") for name in names))
                        self.assertEqual("yoloforge.desktop" in names, os == "linux")
                        self.assertEqual("yoloforge.png" in names, os == "linux")
                        self.assertEqual("yoloforge.svg" in names, os == "linux")
                    if kind == "runner":
                        self.assertEqual("factory-runner@.service" in names, os == "linux")
                    if kind == "server":
                        for required in (
                            "Dockerfile",
                            "compose.yaml",
                            "factory-backup.py",
                            "install-opencode.sh",
                            "install-rtk.py",
                            "rtk-distribution.json",
                            "docs/deployment.md",
                        ):
                            self.assertIn(required, names)
                        self.assertNotIn("factory-runner", names)
                        self.assertNotIn("factory-merger-entrypoint.sh", names)
                    for required in (
                        "token-saving-licenses/LICENSE",
                        "token-saving-licenses/NOTICE",
                        "token-saving-licenses/SKILL.md",
                    ):
                        self.assertIn(required, names)
                    with (
                        mock.patch.object(NATIVE.subprocess, "run") as startup,
                        mock.patch.object(NATIVE, "check_windows_icon") as icon_check,
                    ):
                        NATIVE.check_archive(archive)
                    self.assertEqual(icon_check.call_count, 1 if os == "windows" else 0)
                    expected_binaries = 2 if kind == "gui" else 1
                    if kind == "gui" and os == "windows":
                        isolated = startup.call_args_list[-1]
                        self.assertEqual(Path(isolated.args[0][0]).parent, isolated.kwargs["cwd"])
                    self.assertEqual(startup.call_count, expected_binaries)
                    for index, call in enumerate(startup.call_args_list):
                        runtime_check = kind == "gui" and index == expected_binaries - 1
                        self.assertEqual(
                            call.args[0][1],
                            "--verify-local-runtime" if runtime_check else "--version",
                        )
                        self.assertTrue(Path(call.args[0][0]).is_absolute())
                        self.assertTrue(call.kwargs["check"])
                        self.assertEqual(call.kwargs["timeout"], 90 if runtime_check else 30)
            with self.assertRaisesRegex(ValueError, "missing=.*android.*aab"):
                VERIFY.verify(output, VERSION)
            for ext in ("apk", "aab"):
                name = f"yoloforge-android-{VERSION}.{ext}"
                data = b"Android release test fixture"
                (output / name).write_bytes(data)
                (output / f"{name}.sha256").write_text(
                    f"{VERIFY.hashlib.sha256(data).hexdigest()}  {name}\n"
                )
            VERIFY.verify(output, VERSION)
            (output / "SHA256SUMS").unlink()
            for kind in ("gui", "runner"):
                legacy = output / f"yoloforge-{kind}-{VERSION}-macos-x86_64.tar.gz"
                legacy.write_bytes(b"unexpected Intel package")
                with self.assertRaisesRegex(ValueError, "unexpected=.*macos-x86_64"):
                    VERIFY.verify(output, VERSION)
                legacy.unlink()
            next(output.glob("*.sha256")).write_text("invalid\n")
            with self.assertRaisesRegex(ValueError, "Checksum mismatch"):
                VERIFY.verify(output, VERSION)
            next(output.glob("*.zip")).unlink()
            with self.assertRaisesRegex(ValueError, "Release assets differ"):
                VERIFY.verify(output, VERSION)


if __name__ == "__main__":
    unittest.main()
