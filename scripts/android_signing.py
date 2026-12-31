"""Resolve the existing Android release identity; never create or replace keys."""

import base64
import binascii
import json
import os
from pathlib import Path


def signing_environment(directory=None, environ=None):
    env = dict(os.environ if environ is None else environ)
    if directory is None and env.get("YOLOFORGE_ANDROID_SIGNING_DIR"):
        directory = Path(env["YOLOFORGE_ANDROID_SIGNING_DIR"])
    names = (
        "YOLOFORGE_ANDROID_KEYSTORE",
        "YOLOFORGE_ANDROID_KEY_ALIAS",
        "YOLOFORGE_ANDROID_STORE_PASSWORD",
        "YOLOFORGE_ANDROID_KEY_PASSWORD",
    )
    if directory is None and any(name in env for name in names):
        if not all(env.get(name) for name in names[:3]):
            raise ValueError(
                "Android signing environment is incomplete: keystore, alias and store password are required."
            )
        env.setdefault(names[3], env[names[2]])
        keystore = Path(env[names[0]]).expanduser()
        if not keystore.is_absolute():
            raise ValueError(
                "YOLOFORGE_ANDROID_KEYSTORE must be absolute so archived release builds use the same identity."
            )
        keystore = keystore.resolve()
    else:
        directory = (
            Path(directory)
            if directory is not None
            else (
                Path(env.get("XDG_DATA_HOME", str(Path.home() / ".local/share")))
                / "yoloforge/signing/android"
            )
        )
        directory = directory.expanduser().resolve()
        try:
            config = json.loads((directory / "signing.json").read_text())
            if not all(
                isinstance(config[name], str) and config[name].strip()
                for name in ("keystore", "alias", "password_file")
            ):
                raise ValueError
            password = (directory / config["password_file"]).read_text().strip()
            keystore = (directory / config["keystore"]).resolve()
            env.update(zip(names, (str(keystore), config["alias"], password, password)))
        except (OSError, ValueError, KeyError, TypeError):
            raise ValueError(
                f"Android signing identity unavailable in {directory}. "
                "Provision the existing pinned release identity there, use --signing-dir, "
                "or set YOLOFORGE_ANDROID_KEYSTORE, YOLOFORGE_ANDROID_KEY_ALIAS and "
                "YOLOFORGE_ANDROID_STORE_PASSWORD. Do not generate a replacement key."
            ) from None
    if not keystore.is_file() or not os.access(keystore, os.R_OK):
        raise ValueError(
            "Android release keystore is missing or unreadable; provision the existing pinned identity."
        )
    if not all(env.get(name, "").strip() for name in names[1:]):
        raise ValueError("Android signing alias/password is empty.")
    env[names[0]] = str(keystore)
    return env


def import_factory_identity(directory, environ=None):
    """Materialize explicitly supplied existing CI credentials, never new keys."""
    env = os.environ if environ is None else environ
    names = (
        "FACTORY_INPUT_ANDROID_KEYSTORE_BASE64",
        "FACTORY_INPUT_ANDROID_STORE_PASSWORD",
        "FACTORY_INPUT_ANDROID_KEY_ALIAS",
    )
    if not all(env.get(name, "").strip() for name in names):
        raise ValueError(
            "Factory Android signing secrets are incomplete: "
            "ANDROID_KEYSTORE_BASE64, ANDROID_STORE_PASSWORD and ANDROID_KEY_ALIAS are required."
        )
    try:
        # Standard base64 tools wrap lines and append a newline. Normalize only
        # ASCII transport whitespace; retain strict alphabet/padding validation.
        encoded = env[names[0]].translate(str.maketrans("", "", " \t\r\n\v\f"))
        key = base64.b64decode(encoded, validate=True)
        if not key:
            raise ValueError
    except (ValueError, binascii.Error):
        raise ValueError(
            "ANDROID_KEYSTORE_BASE64 must contain the existing base64-encoded release keystore."
        ) from None
    directory = Path(directory)
    directory.mkdir(mode=0o700)
    contents = {
        "release.p12": key,
        "password": env[names[1]].encode(),
        "signing.json": json.dumps(
            {"keystore": "release.p12", "password_file": "password", "alias": env[names[2]]}
        ).encode(),
    }
    for name, data in contents.items():
        fd = os.open(directory / name, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "wb") as file:
            file.write(data)


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser(
        description="Import existing Factory Android signing secrets into a private temporary directory."
    )
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    try:
        import_factory_identity(args.directory)
    except (ValueError, OSError) as error:
        # Never include malformed credentials or filesystem exception contents.
        parser.exit(
            1,
            (
                str(error)
                if isinstance(error, ValueError)
                else "Cannot materialize temporary Android signing files."
            )
            + "\n",
        )
