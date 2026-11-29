"""Restart only the local runner that performed this release, after reporting."""

import os
from pathlib import Path
import re
import select
import signal
import stat
import subprocess
import sys
import time


def argument(args, key):
    for index, value in enumerate(args):
        if value == key:
            return args[index + 1]
        if value.startswith(key + b"="):
            return value.split(b"=", 1)[1]
    return None


def without_instance_id(args):
    # Let the new process obtain its own registration instance.
    skip = False
    for arg in args:
        if skip:
            skip = False
        elif arg == b"--instance-id":
            skip = True
        elif not arg.startswith(b"--instance-id="):
            yield arg


def exited(fd, timeout_ms):
    poll = select.poll()
    poll.register(fd, select.POLLIN)
    return bool(poll.poll(timeout_ms))


def restart_action(pid, runner_fd):
    proc = Path(f"/proc/{pid}")
    executable = os.readlink(proc / "exe").removesuffix(" (deleted)")
    args = (proc / "cmdline").read_bytes().rstrip(b"\0").split(b"\0")
    runner_id = os.environb[b"FACTORY_RELEASE_RUNNER_ID"]
    if Path(executable).name != "factory-runner" or argument(args[1:], b"--id") != runner_id:
        raise SystemExit("Release-Prozess gehört nicht zum erwarteten lokalen factory-runner.")

    for line in (proc / "cgroup").read_text().splitlines():
        group = line.split(":", 2)[-1]
        unit = group.rsplit("/", 1)[-1]
        if not re.fullmatch(r"factory-runner(?:@[^/]+)?\.service", unit):
            continue
        scope = "--user" if re.search(r"/user@\d+\.service/", group) else "--system"
        systemctl = ["systemctl", scope, "--no-ask-password"]
        def owns_unit():
            main_pid = subprocess.check_output([*systemctl, "show", "-p", "MainPID", "--value", unit])
            return main_pid.strip() == str(pid).encode()

        if not owns_unit():
            raise RuntimeError("Die systemd-Unit gehört nicht mehr zum Release-Runner.")

        def restart_unit():
            if owns_unit() and not exited(runner_fd, 0):
                subprocess.run([*systemctl, "--no-block", "try-restart", unit], check=True)

        return restart_unit

    env = dict(item.split(b"=", 1) for item in (proc / "environ").read_bytes().split(b"\0") if item)
    if env.get(b"YOLOFORGE_GUI_LIFETIME_PIPE") == b"1":
        # The GUI owns this process/PID. Reparenting it would break that ownership.
        raise SystemExit("Dieser Runner gehört zur integrierten lokalen Factory. Einen unabhängigen Desktop- oder systemd-Runner auswählen.")
    if pid == 1 or not os.access(executable, os.X_OK):
        raise SystemExit("Der Runner kann nicht direkt neu gestartet werden. Einen Desktop- oder systemd-Runner auswählen.")
    cwd = os.readlink(proc / "cwd")
    new_args = [executable, *without_instance_id(args[1:])]

    def restart_process():
        # Retain the configured executable, arguments, credential environment and cwd.
        os.chdir(cwd)
        signal.pidfd_send_signal(runner_fd, signal.SIGTERM)
        if not exited(runner_fd, 30_000):
            raise RuntimeError("Runner wurde nicht beendet; keine zweite Instanz gestartet.")
        with open(os.devnull, "rb") as stream:
            os.dup2(stream.fileno(), 0)
        os.execve(executable, new_args, env)

    return restart_process


def main():
    mode, pid_text = sys.argv[1:]
    pid = int(pid_text)
    runner_fd = os.pidfd_open(pid)
    restart = restart_action(pid, runner_fd)
    if mode == "--check":
        return
    if mode != "--schedule" or os.getppid() != pid or exited(runner_fd, 0):
        raise SystemExit("Kein laufender Release-Runner für den Neustart gefunden.")

    directory = Path(os.environ.get("XDG_STATE_HOME") or Path.home() / ".local/state") / "yoloforge"
    directory.mkdir(mode=0o700, parents=True, exist_ok=True)
    log = directory / "release-runner-restart.log"
    log_fd = os.open(log, os.O_WRONLY | os.O_APPEND | os.O_CREAT | os.O_NOFOLLOW | os.O_NONBLOCK, 0o600)
    info = os.fstat(log_fd)
    if not stat.S_ISREG(info.st_mode) or info.st_uid != os.geteuid() or info.st_mode & 0o077:
        raise SystemExit("Runner-Neustart benötigt eine private Logdatei.")
    release_fd = os.pidfd_open(os.getpid())
    ready, acknowledge = os.pipe()
    if os.fork():
        os.close(acknowledge)
        if os.read(ready, 1) != b"1":
            raise SystemExit(f"Runner-Neustart konnte nicht eingeplant werden. Log: {log}")
        print(f"Runner-Neustart nach Release-Ende eingeplant. Log: {log}", flush=True)
        return

    try:
        os.close(ready)
        os.setsid()
        for fd in (1, 2):
            os.dup2(log_fd, fd)
        os.close(log_fd)
        os.write(acknowledge, b"1")
        os.close(acknowledge)
        if not exited(release_fd, 30_000):
            raise RuntimeError("Release-Skript läuft noch; Runner nicht neu gestartet.")
        # Allow the runner to send its final release update before stopping it.
        time.sleep(10)
        if not exited(runner_fd, 0):
            print(f"Release {os.environ.get('FACTORY_RELEASE_ID', '')}: Neustart von Runner-Prozess {pid}", flush=True)
            restart()
    except (OSError, RuntimeError, subprocess.CalledProcessError) as error:
        print(f"Runner-Neustart fehlgeschlagen: {error}", file=sys.stderr, flush=True)
        os._exit(1)
    os._exit(0)


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"Runner-Neustart: {error}") from None
