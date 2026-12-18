"""Resolve the existing Android release identity; never create or replace keys."""
import json
import os
from pathlib import Path


def signing_environment(directory=None, environ=None):
    env = dict(os.environ if environ is None else environ)
    names = ("YOLOFORGE_ANDROID_KEYSTORE", "YOLOFORGE_ANDROID_KEY_ALIAS",
             "YOLOFORGE_ANDROID_STORE_PASSWORD", "YOLOFORGE_ANDROID_KEY_PASSWORD")
    if directory is None and any(name in env for name in names):
        if not all(env.get(name) for name in names[:3]):
            raise ValueError("Android signing environment is incomplete: keystore, alias and store password are required.")
        env.setdefault(names[3], env[names[2]])
        keystore = Path(env[names[0]]).expanduser()
        if not keystore.is_absolute():
            raise ValueError("YOLOFORGE_ANDROID_KEYSTORE must be absolute so archived release builds use the same identity.")
        keystore = keystore.resolve()
    else:
        directory = Path(directory) if directory is not None else (
            Path(env.get("XDG_DATA_HOME", str(Path.home() / ".local/share"))) /
            "yoloforge/signing/android")
        directory = directory.expanduser().resolve()
        try:
            config = json.loads((directory / "signing.json").read_text())
            if not all(isinstance(config[name], str) and config[name].strip()
                       for name in ("keystore", "alias", "password_file")):
                raise ValueError
            password = (directory / config["password_file"]).read_text().strip()
            keystore = (directory / config["keystore"]).resolve()
            env.update(zip(names, (str(keystore), config["alias"], password, password)))
        except (OSError, ValueError, KeyError, TypeError):
            raise ValueError(
                f"Android signing identity unavailable in {directory}. "
                "Provision the existing pinned release identity there, use --signing-dir, "
                "or set YOLOFORGE_ANDROID_KEYSTORE, YOLOFORGE_ANDROID_KEY_ALIAS and "
                "YOLOFORGE_ANDROID_STORE_PASSWORD. Do not generate a replacement key.") from None
    if not keystore.is_file() or not os.access(keystore, os.R_OK):
        raise ValueError("Android release keystore is missing or unreadable; provision the existing pinned identity.")
    if not all(env.get(name, "").strip() for name in names[1:]):
        raise ValueError("Android signing alias/password is empty.")
    env[names[0]] = str(keystore)
    return env
