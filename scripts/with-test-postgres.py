#!/usr/bin/env python3
"""Run a command against an owned, disposable PostgreSQL 16 cluster.

Uses the same checksum-pinned bundles as factoryd. Never starts Factory/OpenCode,
connects to an existing database, or changes the caller's database configuration.
"""
import argparse
import hashlib
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tarfile
import tempfile
import urllib.request


ROOT = Path(__file__).resolve().parents[1]
VERSION = "16.16.0"


def archive_for(target):
    name = f"postgresql-{VERSION}-{target}.tar.gz"
    checksums = {}
    for line in (ROOT / "crates/factoryd/postgres/bundles.sha256").read_text().splitlines():
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        digest, filename = line.split()
        checksums[filename] = digest
    expected = checksums[name]  # Reject unsupported targets before downloading.
    cargo_home = Path(os.environ.get("CARGO_HOME", str(Path.home() / ".cargo")))
    cache = cargo_home / "factory-postgres"
    cache.mkdir(parents=True, exist_ok=True)
    archive = Path(os.environ.get("FACTORY_POSTGRES_ARCHIVE", str(cache / name)))
    if not archive.exists():
        if "FACTORY_POSTGRES_ARCHIVE" in os.environ:
            raise FileNotFoundError(archive)
        url = f"https://github.com/theseus-rs/postgresql-binaries/releases/download/{VERSION}/{name}"
        with tempfile.TemporaryDirectory(dir=cache) as staging:
            download = Path(staging) / name
            with urllib.request.urlopen(url, timeout=300) as source, download.open("wb") as dest:
                while chunk := source.read(1024 * 1024):
                    dest.write(chunk)
            verify_archive(download, expected)
            os.replace(download, archive)
    verify_archive(archive, expected)
    return archive.resolve(), name.removesuffix(".tar.gz")


def verify_archive(path, expected):
    with path.open("rb") as source:
        actual = hashlib.file_digest(source, "sha256").hexdigest()
    if actual != expected:
        raise ValueError(f"PostgreSQL bundle checksum mismatch: {path}")


def run(target, command):
    archive, stem = archive_for(target)
    parent = os.environ.get("RUNNER_TEMP") or os.environ.get("TMPDIR")
    with tempfile.TemporaryDirectory(prefix="yoloforge-test-pg-", dir=parent) as temporary:
        root = Path(temporary).resolve()
        with tarfile.open(archive) as contents:
            contents.extractall(root, filter="data")
        install = root / stem
        suffix = ".exe" if os.name == "nt" else ""
        binary = lambda name: str(install / "bin" / (name + suffix))
        env = os.environ.copy()
        for key in list(env):
            if key.startswith("PG") or key in ("DATABASE_URL", "TEST_DATABASE_URL"):
                env.pop(key)
        pg_env = env.copy()
        pg_env["PATH"] = str(install / "bin") + os.pathsep + pg_env.get("PATH", "")
        if target.endswith("linux-gnu"):
            pg_env["LD_LIBRARY_PATH"] = str(install / "lib") + os.pathsep + pg_env.get("LD_LIBRARY_PATH", "")
        password = secrets.token_hex(32)
        password_file = root / "password"
        password_file.write_text(password + "\n")
        password_file.chmod(0o600)
        data = root / "data"
        server_log = root / "postgres.log"
        init_log = root / "initdb.log"
        with init_log.open("w") as log:
            initialized = subprocess.run([
                binary("initdb"), "-D", str(data), "--username=postgres",
                "--encoding=UTF8", "--locale=C", "--auth=scram-sha-256",
                "--pwfile", str(password_file),
            ], env=pg_env, stdout=log, stderr=subprocess.STDOUT, timeout=60)
        if initialized.returncode:
            print(init_log.read_text(errors="replace"), flush=True)
            initialized.check_returncode()
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            port = listener.getsockname()[1]
        options = f"-h 127.0.0.1 -p {port} -c unix_socket_directories= -c max_connections=200 -c shared_buffers=64MB"
        try:
            subprocess.run([
                binary("pg_ctl"), "-D", str(data), "-l", str(server_log),
                "-o", options, "-w", "-t", "60", "start",
            ], env=pg_env, check=True, timeout=75)
            env["TEST_DATABASE_URL"] = (
                f"postgresql://postgres:{password}@127.0.0.1:{port}/postgres"
                "?sslmode=disable&connect_timeout=5"
            )
            env["FACTORY_POSTGRES_ARCHIVE"] = str(archive)
            # Bound the independent Store pools on small hosted runners.
            env.setdefault("RUST_TEST_THREADS", "4")
            return subprocess.run(command, env=env).returncode
        except subprocess.CalledProcessError:
            if server_log.exists():
                print(server_log.read_text(errors="replace"), flush=True)
            raise
        finally:
            # Only this disposable cluster is stopped, including on test failure.
            if (data / "postmaster.pid").exists():
                subprocess.run([
                    binary("pg_ctl"), "-D", str(data), "-m", "immediate",
                    "-w", "-t", "60", "stop",
                ], env=pg_env, check=True, timeout=75)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", required=True)
    parser.add_argument("command", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    command = args.command[1:] if args.command[:1] == ["--"] else args.command
    if not command:
        parser.error("Pass a test command after --")
    raise SystemExit(run(args.target, command))


if __name__ == "__main__":
    main()
