#!/usr/bin/env python3
"""Check release-signing configuration without reading or creating any keys."""

import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def check(root=ROOT):
    scratch = os.environ.get("TMPDIR") or (
        "/tmp/opencode" if Path("/tmp/opencode").is_dir() else None
    )
    with tempfile.TemporaryDirectory(prefix="yoloforge-signing-dsl-", dir=scratch) as temporary:
        # A non-existent fixture path activates the signing DSL. Gradle's help
        # task configures both variants without opening a keystore or signing.
        env = dict(
            os.environ,
            YOLOFORGE_ANDROID_KEYSTORE=str(Path(temporary) / "fixture.p12"),
            YOLOFORGE_ANDROID_STORE_PASSWORD="fixture",
            YOLOFORGE_ANDROID_KEY_ALIAS="fixture",
            YOLOFORGE_ANDROID_KEY_PASSWORD="fixture",
        )
        wrapper = "gradlew.bat" if os.name == "nt" else "gradlew"
        return subprocess.run(
            [
                str(root / "android" / wrapper),
                "--no-daemon",
                "--project-cache-dir",
                str(Path(temporary) / "gradle"),
                "help",
                "--warning-mode",
                "fail",
                "--console",
                "plain",
            ],
            cwd=root / "android",
            env=env,
            check=False,
        ).returncode


if __name__ == "__main__":
    raise SystemExit(check())
