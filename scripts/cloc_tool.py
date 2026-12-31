"""Resolve cloc, provisioning a verified upstream release when PATH lacks it."""

import hashlib
import os
from pathlib import Path
import shutil
import tempfile
import urllib.request


VERSION = "2.08"
PINS = {
    "exe": "4529557d957ade0dd45746eae10e9c51ee01061bb617eeeab256672faf6e42c6",
    "pl": "0a551a86c7785880bcaa0fdfe6107c064abfbebc7cc26b7eaeac423fe2c0d49e",
}
MAX_BYTES = 16 * 1024 * 1024


def cache_directory():
    # Keep downloaded tools outside source trees, including archived preflights.
    if os.name == "nt":
        base = Path(os.environ.get("LOCALAPPDATA", Path.home() / "AppData" / "Local"))
    else:
        base = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache"))
    return base / "yoloforge" / "tools" / "cloc" / VERSION


def verified(data, suffix):
    if hashlib.sha256(data).hexdigest() != PINS[suffix]:
        raise ValueError(f"cloc {VERSION} checksum differs from the repository pin")
    return data


def provision(directory=None, *, windows=None):
    windows = os.name == "nt" if windows is None else windows
    suffix = "exe" if windows else "pl"
    if not windows and not shutil.which("perl"):
        raise FileNotFoundError(2, "cloc requires Perl on this platform", "perl")
    directory = cache_directory() if directory is None else Path(directory)
    target = directory / f"cloc-{VERSION}.{suffix}"
    if target.is_file():
        verified(target.read_bytes(), suffix)
        return str(target)
    url = f"https://github.com/AlDanial/cloc/releases/download/v{VERSION}/{target.name}"
    with urllib.request.urlopen(url, timeout=20) as response:
        data = response.read(MAX_BYTES + 1)
    if len(data) > MAX_BYTES:
        raise ValueError("cloc exceeds download size budget")
    verified(data, suffix)
    directory.mkdir(parents=True, exist_ok=True)
    # Atomic replacement also supports concurrent validation processes.
    with tempfile.NamedTemporaryFile(dir=directory, delete=False) as staged:
        path = Path(staged.name)
        try:
            staged.write(data)
            staged.flush()
            os.fsync(staged.fileno())
        except BaseException:
            path.unlink()
            raise
    try:
        os.replace(path, target)
    finally:
        path.unlink(missing_ok=True)
    return str(target)


def resolve(cloc=None):
    # An explicit override is authoritative; never replace a broken user path.
    if cloc is not None:
        return cloc
    return shutil.which("cloc") or provision()
