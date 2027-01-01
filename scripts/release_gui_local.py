"""Update the Linux GUI alongside the existing release-runner update mechanism."""

import argparse
import fcntl
import os
from pathlib import Path
import select
import shutil
import signal
import subprocess
import tempfile
import time


def desktop(proc_root=Path("/proc")):
    found = []
    try:
        for proc in proc_root.iterdir():
            if not proc.name.isdigit():
                continue
            try:
                if proc.stat().st_uid != os.getuid():
                    continue
                executable = proc.joinpath("exe")
                binary = executable.readlink()
                if binary.name not in ("yoloforge-gui", "yoloforge-gui (deleted)"):
                    continue
                fd = os.pidfd_open(int(proc.name))
                try:
                    # Pin before reading launch data, and recheck the path.
                    if executable.readlink() != binary:
                        raise ValueError("Linux GUI process identity changed")
                    if binary.name == "yoloforge-gui (deleted)":
                        try:
                            unlinked = not executable.samefile(binary)
                        except FileNotFoundError:
                            unlinked = True
                        if not unlinked:
                            raise ValueError("The GUI executable has an unexpected literal name")
                    binary = binary.with_name("yoloforge-gui")
                    if binary.is_symlink() or not os.access(binary.parent, os.W_OK):
                        raise ValueError("Linux GUI installation is not writable")
                    argv = proc.joinpath("cmdline").read_bytes().rstrip(b"\0").split(b"\0")
                    env = dict(
                        item.split(b"=", 1)
                        for item in proc.joinpath("environ").read_bytes().split(b"\0")
                        if item
                    )
                    found.append((fd, binary, argv, env, proc.joinpath("cwd").readlink()))
                except BaseException:
                    os.close(fd)
                    raise
            except (FileNotFoundError, ProcessLookupError, PermissionError):
                continue
        if len(found) > 1:
            raise ValueError("Several Linux GUIs are running; no installation selected")
        if found:
            return found.pop()
        runner = proc_root / os.environ["YOLOFORGE_RELEASE_RUNNER_PID"] / "exe"
        candidates = [
            runner.readlink().with_name("yoloforge-gui"),
            Path.home() / ".local/bin/yoloforge-gui",
        ]
        for binary in candidates:
            if binary.is_file() and not binary.is_symlink() and os.access(binary.parent, os.W_OK):
                return None, binary, [], {}, None
        raise ValueError("No installed Linux GUI was found beside the runner or in ~/.local/bin")
    finally:
        for item in found:
            os.close(item[0])


def stage(source, binary):
    fd, name = tempfile.mkstemp(prefix="." + binary.name + ".release-", dir=binary.parent)
    os.close(fd)
    path = Path(name)
    try:
        shutil.copyfile(source, path)
        path.chmod(0o755)
        return path
    except BaseException:
        path.unlink(missing_ok=True)
        raise


def apply_update(identity, staged, companion=None):
    fd, binary, argv, env, cwd = identity
    running = fd is not None and not select.select([fd], [], [], 0)[0]
    if running:
        # SDL translates SIGTERM to its normal quit event, including persistence.
        try:
            signal.pidfd_send_signal(fd, signal.SIGTERM)
        except ProcessLookupError:
            running = False
        if not select.select([fd], [], [], 30)[0]:
            raise RuntimeError("Linux GUI did not close; installed files remain unchanged")
    if companion is not None:
        os.replace(companion, binary.with_name("factory-runner"))
    os.replace(staged, binary)
    if running:
        subprocess.Popen(argv, executable=binary, cwd=cwd, env=env, start_new_session=True)


def main(source=None):
    identity = desktop()
    fd, binary, _, _, _ = identity
    if source is None:
        if fd is not None:
            os.close(fd)
        return
    staged = companion = None
    lock = None
    try:
        lock = os.open(
            binary.with_suffix(".release.lock"), os.O_CREAT | os.O_NOFOLLOW | os.O_RDWR, 0o600
        )
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        staged = stage(source / "yoloforge-gui", binary)
        runner = Path("/proc") / os.environ["YOLOFORGE_RELEASE_RUNNER_PID"] / "exe"
        runner_binary = runner.readlink().with_name("factory-runner")
        if runner_binary != binary.with_name("factory-runner"):
            companion = stage(source / "factory-runner", binary.with_name("factory-runner"))
        log_fd, log = tempfile.mkstemp(
            prefix="local-gui-release-", suffix=".log", dir=os.environ["FACTORY_PROJECT_CACHE"]
        )
        if os.fork():
            os.close(log_fd)
            os.close(lock)
            if fd is not None:
                os.close(fd)
            print(f"Linux GUI-Update eingeplant (in 30 Sekunden). Log: {log}", flush=True)
            return
    except BaseException:
        if staged is not None:
            staged.unlink(missing_ok=True)
        if companion is not None:
            companion.unlink(missing_ok=True)
        if fd is not None:
            os.close(fd)
        if lock is not None:
            os.close(lock)
        raise
    status = 1
    try:
        os.setsid()
        os.dup2(os.open(os.devnull, os.O_RDONLY), 0)
        os.dup2(log_fd, 1)
        os.dup2(log_fd, 2)
        time.sleep(30)
        apply_update(identity, staged, companion)
        status = 0
    except Exception as error:
        print(f"Linux GUI-Update fehlgeschlagen: {error}", flush=True)
        status = 1
    finally:
        staged.unlink(missing_ok=True)
        if companion is not None:
            companion.unlink(missing_ok=True)
        os._exit(status)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--binaries", type=Path)
    args = parser.parse_args()
    if not args.check and args.binaries is None:
        parser.error("Use --check or --binaries DIRECTORY")
    main(None if args.check else args.binaries)
