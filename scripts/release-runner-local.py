#!/usr/bin/env python3
"""Schedule an in-place upgrade of the directly launched Linux release runner."""
import fcntl
import os
from pathlib import Path
import select
import shutil
import signal
import sys
import tempfile
import time


def parent(pid):
    return int((Path("/proc") / str(pid) / "stat").read_text().rsplit(")", 1)[1].split()[1])


def runner():
    pid = int(os.environ["YOLOFORGE_RELEASE_RUNNER_PID"])
    fd = os.pidfd_open(pid)
    if pid != parent(os.getppid()):
        raise ValueError("Der Release-Runner ist nicht der Elternprozess des Release-Skripts.")
    proc = Path("/proc") / str(pid)
    binary = proc.joinpath("exe").readlink()
    argv = proc.joinpath("cmdline").read_bytes().rstrip(b"\0").split(b"\0")
    runner_id = os.fsencode(os.environ["FACTORY_RELEASE_RUNNER_ID"])
    args = list(zip(argv, argv[1:]))
    if binary.name != "factory-runner" or (b"--id", runner_id) not in args:
        raise ValueError("Der ausführende lokale Runner passt nicht zur Release-Runner-ID.")
    if not os.access(binary.parent, os.W_OK):
        raise ValueError("Das Verzeichnis des laufenden Runner-Binarys ist nicht beschreibbar.")
    env = dict(item.split(b"=", 1) for item in proc.joinpath("environ").read_bytes().split(b"\0") if item)
    return fd, binary, argv, env, proc.joinpath("cwd").readlink()


def main(source):
    fd, binary, argv, env, cwd = runner()
    if source == "--check":
        return
    lock = os.open(binary.with_suffix(".release.lock"), os.O_CREAT | os.O_NOFOLLOW | os.O_RDWR, 0o600)
    fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    staging_fd, name = tempfile.mkstemp(prefix=".factory-runner-release-", dir=binary.parent)
    os.close(staging_fd)
    staged = Path(name)
    try:
        shutil.copyfile(source, staged)
        staged.chmod(0o755)
        log_fd, log = tempfile.mkstemp(prefix="local-runner-release-", suffix=".log",
                                      dir=os.environ.get("FACTORY_PROJECT_CACHE"))
        if os.fork():
            print(f"Lokales Runner-Update eingeplant (in 30 Sekunden). Log: {log}", flush=True)
            return
    except Exception:
        staged.unlink(missing_ok=True)
        raise

    try:
        os.setsid()
        os.dup2(os.open(os.devnull, os.O_RDONLY), 0)
        os.dup2(log_fd, 1)
        os.dup2(log_fd, 2)
        time.sleep(30)
        # A pidfd cannot signal an unrelated process even if the PID is reused.
        signal.pidfd_send_signal(fd, signal.SIGTERM)
        if not select.select([fd], [], [], 30)[0]:
            raise RuntimeError("Der bisherige Runner wurde nicht beendet; das Binary bleibt unverändert.")
        os.chdir(cwd)
        os.replace(staged, binary)
        os.execve(binary, argv, env)
    except Exception as error:
        print(f"Lokales Runner-Update fehlgeschlagen: {error}", file=sys.stderr, flush=True)
    finally:
        staged.unlink(missing_ok=True)
        os._exit(1)


if __name__ == "__main__":
    try:
        main(sys.argv[1])
    except (OSError, ValueError, KeyError) as error:
        sys.exit(f"Lokales Runner-Deployment nicht möglich: {error}")
