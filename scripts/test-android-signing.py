#!/usr/bin/env python3
"""Inert signing input fixtures: no keys, Gradle, services or network."""

import base64
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from android_signing import import_factory_identity, signing_environment

ROOT = Path(__file__).resolve().parents[1]


class SigningTests(unittest.TestCase):
    def test_wrapped_factory_base64_preserves_exact_bytes(self):
        key = bytes(range(256)) * 4
        encoded = base64.b64encode(key).decode()
        variants = [
            encoded,
            encoded + "\n",
            base64.encodebytes(key).decode(),
            " \t" + "\r\n".join(encoded[i : i + 64] for i in range(0, len(encoded), 64)) + "\r\n",
        ]
        for value in variants:
            with self.subTest(format=variants.index(value)), tempfile.TemporaryDirectory() as raw:
                directory = Path(raw) / "signing"
                import_factory_identity(
                    directory,
                    {
                        "FACTORY_INPUT_ANDROID_KEYSTORE_BASE64": value,
                        "FACTORY_INPUT_ANDROID_STORE_PASSWORD": "private",
                        "FACTORY_INPUT_ANDROID_KEY_ALIAS": "existing",
                    },
                )
                self.assertEqual((directory / "release.p12").read_bytes(), key)
                self.assertEqual((directory / "release.p12").stat().st_mode & 0o777, 0o600)

    def test_whitespace_normalization_does_not_accept_invalid_credentials(self):
        for value in (
            " \r\n\t",
            "!!!!",
            "Zg",
            "Zg==\n!private",
            "Zg==\u00a0",
            '"Zg=="',
            "Zg==\r\nZg==",
        ):
            with self.subTest(format="invalid"), tempfile.TemporaryDirectory() as raw:
                directory = Path(raw) / "signing"
                with self.assertRaises(ValueError) as error:
                    import_factory_identity(
                        directory,
                        {
                            "FACTORY_INPUT_ANDROID_KEYSTORE_BASE64": value,
                            "FACTORY_INPUT_ANDROID_STORE_PASSWORD": "private-password",
                            "FACTORY_INPUT_ANDROID_KEY_ALIAS": "private-alias",
                        },
                    )
                self.assertNotIn("private", str(error.exception))
                self.assertFalse(directory.exists())

    def test_factory_secrets_use_existing_identity_with_private_files(self):
        with tempfile.TemporaryDirectory() as raw:
            directory = Path(raw) / "signing"
            env = {
                "FACTORY_INPUT_ANDROID_KEYSTORE_BASE64": base64.b64encode(
                    b"existing inert key"
                ).decode(),
                "FACTORY_INPUT_ANDROID_STORE_PASSWORD": "private",
                "FACTORY_INPUT_ANDROID_KEY_ALIAS": "existing",
            }
            import_factory_identity(directory, env)
            self.assertEqual((directory / "release.p12").read_bytes(), b"existing inert key")
            self.assertEqual(directory.stat().st_mode & 0o777, 0o700)
            for path in directory.iterdir():
                self.assertEqual(path.stat().st_mode & 0o777, 0o600)
            result = signing_environment(
                environ={
                    "YOLOFORGE_ANDROID_SIGNING_DIR": str(directory),
                    "YOLOFORGE_ANDROID_KEYSTORE": "/wrong",
                }
            )
            self.assertEqual(result["YOLOFORGE_ANDROID_KEY_ALIAS"], "existing")
            self.assertEqual(result["YOLOFORGE_ANDROID_STORE_PASSWORD"], "private")
            with self.assertRaises(FileExistsError):
                import_factory_identity(directory, env)

    def test_invalid_factory_secrets_create_nothing_and_do_not_leak(self):
        with tempfile.TemporaryDirectory() as raw:
            directory = Path(raw) / "signing"
            for env in (
                {},
                {"FACTORY_INPUT_ANDROID_KEYSTORE_BASE64": "private-invalid"},
                {
                    "FACTORY_INPUT_ANDROID_KEYSTORE_BASE64": "private-invalid",
                    "FACTORY_INPUT_ANDROID_STORE_PASSWORD": "private-password",
                    "FACTORY_INPUT_ANDROID_KEY_ALIAS": "private-alias",
                },
            ):
                with self.assertRaises(ValueError) as error:
                    import_factory_identity(directory, env)
                self.assertNotIn("private-", str(error.exception))
                self.assertFalse(directory.exists())

    def fixture(self, directory):
        directory.mkdir(parents=True, exist_ok=True)
        (directory / "signing.json").write_text(
            json.dumps({"keystore": "release.p12", "alias": "fixture", "password_file": "password"})
        )
        (directory / "password").write_text("fixture-secret\n")
        (directory / "release.p12").write_bytes(b"inert fixture, not a key")

    def test_explicit_and_xdg_directory_preserve_existing_identity(self):
        with tempfile.TemporaryDirectory() as raw:
            directory = Path(raw) / "yoloforge/signing/android"
            self.fixture(directory)
            for explicit, env in [(directory, {}), (None, {"XDG_DATA_HOME": raw})]:
                with self.subTest(explicit=explicit):
                    result = signing_environment(explicit, env)
                    self.assertEqual(
                        result["YOLOFORGE_ANDROID_KEYSTORE"],
                        str((directory / "release.p12").resolve()),
                    )
                    self.assertEqual(result["YOLOFORGE_ANDROID_STORE_PASSWORD"], "fixture-secret")
                    self.assertEqual(result["YOLOFORGE_ANDROID_KEY_PASSWORD"], "fixture-secret")
                    self.assertEqual(result["YOLOFORGE_ANDROID_KEY_ALIAS"], "fixture")

    def test_environment_signing_needs_no_signing_json(self):
        with tempfile.TemporaryDirectory() as raw:
            key = Path(raw) / "existing.p12"
            key.write_bytes(b"fixture")
            env = {
                "YOLOFORGE_ANDROID_KEYSTORE": str(key),
                "YOLOFORGE_ANDROID_KEY_ALIAS": "fixture",
                "YOLOFORGE_ANDROID_STORE_PASSWORD": "private",
            }
            self.assertEqual(
                signing_environment(environ=env)["YOLOFORGE_ANDROID_KEY_PASSWORD"], "private"
            )
            env["YOLOFORGE_ANDROID_KEY_PASSWORD"] = "separate"
            self.assertEqual(
                signing_environment(environ=env)["YOLOFORGE_ANDROID_KEY_PASSWORD"], "separate"
            )
            self.assertFalse((Path(raw) / "signing.json").exists())

    def test_explicit_directory_overrides_partial_environment(self):
        with tempfile.TemporaryDirectory() as raw:
            directory = Path(raw)
            self.fixture(directory)
            result = signing_environment(directory, {"YOLOFORGE_ANDROID_KEYSTORE": "invalid"})
            self.assertEqual(
                result["YOLOFORGE_ANDROID_KEYSTORE"], str((directory / "release.p12").resolve())
            )

    def test_relative_environment_keystore_cannot_change_identity_in_archive(self):
        with self.assertRaisesRegex(ValueError, "must be absolute"):
            signing_environment(
                environ={
                    "YOLOFORGE_ANDROID_KEYSTORE": "relative.p12",
                    "YOLOFORGE_ANDROID_KEY_ALIAS": "fixture",
                    "YOLOFORGE_ANDROID_STORE_PASSWORD": "private",
                }
            )

    def test_invalid_inputs_fail_without_creation_or_secret_diagnostics(self):
        with tempfile.TemporaryDirectory() as raw:
            directory = Path(raw)
            with self.assertRaisesRegex(ValueError, "existing pinned release identity"):
                signing_environment(directory, {})
            self.assertEqual(list(directory.iterdir()), [])
            for value in ("not json", "[]", '{"alias":"secret-value"}'):
                (directory / "signing.json").write_text(value)
                with self.assertRaises(ValueError) as error:
                    signing_environment(directory, {})
                self.assertNotIn("secret-value", str(error.exception))
            self.fixture(directory)
            (directory / "password").write_text("")
            with self.assertRaisesRegex(ValueError, "empty"):
                signing_environment(directory, {})
            (directory / "password").write_text("private")
            (directory / "release.p12").unlink()
            with self.assertRaisesRegex(ValueError, "missing or unreadable"):
                signing_environment(directory, {})
            with self.assertRaisesRegex(ValueError, "incomplete"):
                signing_environment(environ={"YOLOFORGE_ANDROID_STORE_PASSWORD": "secret-value"})

    def test_check_only_cli_success_and_failure_never_build_or_create_keys(self):
        with tempfile.TemporaryDirectory() as raw:
            directory = Path(raw) / "identity"
            self.fixture(directory)
            env = {
                key: value
                for key, value in os.environ.items()
                if not key.startswith("YOLOFORGE_ANDROID_")
            }
            # A sentinel would fail loudly if the check ever invoked Java/Gradle.
            env.update(JAVA_HOME=str(Path(raw) / "no-java"), ANDROID_HOME=str(Path(raw) / "no-sdk"))
            command = [
                sys.executable,
                str(ROOT / "scripts/android-release.py"),
                "--signing-dir",
                str(directory),
                "--check-signing",
            ]
            original = {p.name: p.read_bytes() for p in directory.iterdir()}
            result = subprocess.run(command, env=env, capture_output=True, timeout=5)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual({p.name: p.read_bytes() for p in directory.iterdir()}, original)
            (directory / "signing.json").unlink()
            result = subprocess.run(command, env=env, capture_output=True, timeout=5)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn(b"existing pinned release identity", result.stderr)
            self.assertNotIn(b"Traceback", result.stderr)
            self.assertFalse((directory / "signing.json").exists())
            result = subprocess.run(
                [*command, "--init-signing"], env=env, capture_output=True, timeout=5
            )
            self.assertEqual(result.returncode, 2)


if __name__ == "__main__":
    unittest.main()
