#!/usr/bin/env python3
"""Real processes: two runners, two CLI clients and daemon restart."""

import argparse
import json
import os
from pathlib import Path
from cargo_paths import profile_dir
from factory_smoke import listening_address
import subprocess
import tempfile
import time
import urllib.error
import urllib.request
import uuid

ROOT = Path(__file__).resolve().parents[1]


def check(condition, message):
    if not condition:
        raise RuntimeError(message)


def wait_for(predicate, timeout=25):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            result = predicate()
            if result:
                return result
        except (OSError, ValueError):
            pass
        time.sleep(0.2)
    raise RuntimeError("condition did not become true within deadline")


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=8)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=5)
    if process.stdout:
        process.stdout.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--opencode-registration", type=Path)
    args = parser.parse_args()
    env = {
        **os.environ,
        "FACTORY_TOKEN": uuid.uuid4().hex + uuid.uuid4().hex,
        "TERM": "xterm-256color",
    }
    processes = []
    Path("/tmp/opencode").mkdir(exist_ok=True)
    temporary = tempfile.TemporaryDirectory(prefix="factory-smoke-", dir="/tmp/opencode")
    database = str(Path(temporary.name) / "factory.db")

    def spawn(binary, *arguments):
        process = subprocess.Popen(
            [str(profile_dir() / binary), *arguments],
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            cwd=ROOT,
        )
        processes.append(process)
        return process

    def daemon(address):
        process = spawn("factoryd", "--listen", address, "--database", database)
        return process, listening_address(process)

    try:
        server, address = daemon("127.0.0.1:0")
        url = "http://" + address

        def snapshot():
            request = urllib.request.Request(
                url + "/v1/snapshot",
                headers={
                    "Authorization": "Bearer " + env["FACTORY_TOKEN"],
                    "x-factory-protocol": "2",
                },
            )
            opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
            with opener.open(request, timeout=2) as response:
                return json.load(response)

        extra = (
            ["--opencode-registration", str(args.opencode_registration.resolve())]
            if args.opencode_registration
            else []
        )
        local_id = str(uuid.uuid4())
        mapping = Path(temporary.name) / "repositories.json"
        mapping.write_text("{}")
        local_args = (
            "--server",
            url,
            "--id",
            local_id,
            "--name",
            "smoke-local",
            "--journal",
            str(Path(temporary.name) / "local.db"),
            "--repositories",
            str(mapping),
            *extra,
        )
        local = spawn("factory-runner", *local_args)
        remote = spawn(
            "factory-runner",
            "--server",
            url,
            "--id",
            str(uuid.uuid4()),
            "--name",
            "smoke-server",
            "--location",
            "server",
            "--journal",
            str(Path(temporary.name) / "remote.db"),
        )
        wait_for(lambda: len(snapshot()["runners"]) == 2)
        before = snapshot()

        def cli(*args):
            result = subprocess.run(
                [str(profile_dir() / "yoloforge"), "--server", url, *args],
                env=env,
                capture_output=True,
                text=True,
                timeout=10,
            )
            check(result.returncode == 0, f"CLI mutation failed: {result.stderr}")
            return json.loads(result.stdout)

        repository = Path(temporary.name) / "source"
        repository.mkdir()

        def git(*arguments):
            result = subprocess.run(
                ["git", "-C", str(repository), *arguments],
                capture_output=True,
                text=True,
                timeout=10,
            )
            check(result.returncode == 0, "test Git setup failed")

        git("init", "-b", "main")
        git("config", "user.name", "Factory Smoke")
        git("config", "user.email", "factory@example.invalid")
        (repository / "file.txt").write_text("initial\n")
        git("add", "file.txt")
        git("commit", "-m", "initial")
        project = cli(
            "project", "create", "--name", "smoke-project", "--repository", str(repository)
        )
        request_id = str(uuid.uuid4())
        create = (
            "ticket",
            "create",
            "--project",
            project["id"],
            "--title",
            "smoke-ticket",
            "--request-id",
            request_id,
        )
        ticket = cli(*create)
        check(cli(*create) == ticket, "CLI retry duplicated ticket")
        changed = cli(
            "ticket", "update", ticket["id"], "--expected-revision", "1", "--status", "ready"
        )
        check(changed["revision"] == 2 and changed["status"] == "ready", "CLI update failed")
        cursor = snapshot()["event_cursor"]
        check(cursor == 3, "mutations/event count differ")
        print("PASS CLI project/ticket creation, request deduplication and revision update")
        knowledge_request = str(uuid.uuid4())
        knowledge_args = (
            "knowledge",
            "add",
            "--project",
            project["id"],
            "--ticket",
            ticket["id"],
            "--title",
            "Testentscheidung",
            "--content",
            "Grüße: lokale Änderungen erhalten",
            "--source",
            "smoke operator",
            "--request-id",
            knowledge_request,
        )
        note = cli(*knowledge_args)
        check(cli(*knowledge_args) == note, "knowledge retry duplicated note")
        check(
            cli("knowledge", "context", "--project", project["id"])["notes"] == [],
            "ticket knowledge leaked into project-only context",
        )
        context = cli("knowledge", "context", "--project", project["id"], "--ticket", ticket["id"])
        check(context["notes"][0]["id"] == note["id"], "ticket knowledge missing")
        check(
            cli("knowledge", "retire", note["id"], "--expected-revision", "1")["retired"],
            "knowledge retirement failed",
        )
        check(
            cli("knowledge", "context", "--project", project["id"], "--ticket", ticket["id"])[
                "notes"
            ]
            == [],
            "retired knowledge still selected",
        )
        check(
            cli("knowledge", "list", "--project", project["id"])[0]["content"] == note["content"],
            "retirement lost provenance",
        )
        print(
            "PASS knowledge CLI/API deduplication, ticket scope, context selection and retirement"
        )
        branch = "feature/grüße"
        scoped_args = (
            "knowledge",
            "add",
            "--project",
            project["id"],
            "--branch",
            branch,
            "--title",
            "Branch decision",
            "--content",
            "Old local rule",
            "--source",
            "smoke operator",
        )
        scoped = cli(*scoped_args)
        check(
            cli("knowledge", "context", "--project", project["id"])["notes"] == [],
            "branch knowledge leaked into project-wide context",
        )
        check(
            cli("knowledge", "context", "--project", project["id"], "--branch", "other")["notes"]
            == [],
            "branch knowledge leaked into another branch",
        )
        replacement_args = (
            "knowledge",
            "add",
            "--project",
            project["id"],
            "--branch",
            branch,
            "--title",
            "Corrected branch decision",
            "--content",
            "New local rule",
            "--source",
            "corrected operator decision",
            "--supersedes",
            scoped["id"],
            "--supersedes-revision",
            "1",
            "--request-id",
            str(uuid.uuid4()),
        )
        replacement = cli(*replacement_args)
        check(cli(*replacement_args) == replacement, "replacement replay duplicated a note")
        branch_context = cli("knowledge", "context", "--project", project["id"], "--branch", branch)
        check(
            [n["id"] for n in branch_context["notes"]] == [replacement["id"]],
            "superseded note still active",
        )
        old = next(
            n
            for n in cli("knowledge", "list", "--project", project["id"])
            if n["id"] == scoped["id"]
        )
        check(cli("knowledge", "show", old["id"]) == old, "historic note lookup differs")
        check(
            old["retired"]
            and old["superseded_by"] == replacement["id"]
            and replacement["supersedes"] == old["id"],
            "replacement provenance broken",
        )
        print("PASS branch-scoped knowledge CLI/API and atomic revision-protected supersession")
        stream = cli(
            "stream",
            "create",
            "--project",
            project["id"],
            "--goal",
            "smoke-stream",
            "--runner",
            local_id,
            "--ticket",
            ticket["id"],
        )
        command = cli("stream", "check", stream["id"], "--expected-revision", "1")
        wait_for(lambda: snapshot()["commands"][0]["state"] in ("succeeded", "failed"))
        completed = snapshot()
        expected_state = "succeeded" if args.opencode_registration else "failed"
        check(completed["commands"][0]["state"] == expected_state, "unexpected readiness result")
        cursor = completed["event_cursor"]
        print("PASS stream command delivered, acknowledged, executed and durably reported")
        if args.opencode_registration:
            check(
                next(r for r in before["runners"] if r["name"] == "smoke-local")["opencode"][
                    "status"
                ]
                == "ready",
                "OpenCode adapter did not report ready",
            )
            print("PASS actual OpenCode registration read and version checked")
        clients = [
            subprocess.Popen(
                [str(profile_dir() / "yoloforge"), "--server", url, "--snapshot"],
                env=env,
                stdout=subprocess.PIPE,
                text=True,
            )
            for _ in range(2)
        ]
        for client in clients:
            output, _ = client.communicate(timeout=10)
            check(
                client.returncode == 0 and len(json.loads(output)["runners"]) == 2,
                "CLI snapshot failed",
            )
        print("PASS two independent clients see both runners")
        check(
            local.poll() is None and remote.poll() is None, "closing CLI clients stopped a runner"
        )
        # Freeze writers before measuring the durable restart boundary. Runner
        # reconciliation may append events after the first completed snapshot.
        stop(local)
        stop(remote)
        completed = snapshot()
        cursor = completed["event_cursor"]
        stop(server)
        _, same_address = daemon(address)
        check(same_address == address, "restart changed bind address")
        after = snapshot()
        check(after["boot_id"] != before["boot_id"], "server boot identity did not change")
        for field in ("projects", "tickets", "event_cursor"):
            check(
                after[field] == completed[field],
                f"{field} did not survive restart: before={completed[field]!r}, after={after[field]!r}",
            )
        check(
            cli(*create) == ticket and snapshot()["event_cursor"] == cursor,
            "post-restart request replay failed",
        )
        check(
            after["streams"] == completed["streams"] and after["commands"] == completed["commands"],
            "work state lost on restart",
        )
        local = spawn("factory-runner", *local_args)
        remote = spawn(*remote.args)
        wait_for(lambda: len(snapshot()["runners"]) == 2)
        check(
            {r["id"] for r in snapshot()["runners"]} == {r["id"] for r in before["runners"]},
            "runner identity changed",
        )
        # Queue work while its owner is stopped, then restart both processes.
        stop(local)
        cli(
            "stream",
            "check",
            stream["id"],
            "--expected-revision",
            str(after["streams"][0]["revision"]),
        )
        for process in processes:
            if process.poll() is None and process.args[0].endswith("/factoryd"):
                stop(process)
        daemon(address)
        local = spawn("factory-runner", *local_args)
        wait_for(
            lambda: len(snapshot()["commands"]) == 2
            and snapshot()["commands"][1]["state"] == expected_state
        )
        check(
            snapshot()["commands"][0] == completed["commands"][0],
            "completed work changed during restart",
        )
        print("PASS queued command survives daemon and runner restart with the same journal")
        print(
            "PASS PostgreSQL project/ticket state, event cursor and request journal survive restart"
        )
        print("PASS daemon restart: both runners re-register with stable IDs")
        (repository / "file.txt").write_text("user changes\n")
        cli(
            "repository",
            "register",
            "--project",
            project["id"],
            "--directory",
            str(repository),
            "--repositories",
            str(mapping),
        )
        second_stream = cli(
            "stream",
            "create",
            "--project",
            project["id"],
            "--goal",
            "second workspace",
            "--runner",
            local_id,
        )

        def prepare(stream_id):
            revision = next(s["revision"] for s in snapshot()["streams"] if s["id"] == stream_id)
            command = cli("stream", "prepare", stream_id, "--expected-revision", str(revision))

            def finished_workspace():
                current = next(c for c in snapshot()["commands"] if c["id"] == command["id"])
                if current["state"] == "failed":
                    raise RuntimeError("workspace preparation failed: " + str(current["result"]))
                return current if current["state"] == "succeeded" else None

            return wait_for(finished_workspace)["result"]["workspace"]

        first_workspace = prepare(stream["id"])
        second_workspace = prepare(second_stream["id"])
        first_path = Path(first_workspace["path"])
        second_path = Path(second_workspace["path"])
        check(first_path != second_path, "streams share a worktree")
        (first_path / "file.txt").write_text("stream A\n")
        (second_path / "file.txt").write_text("stream B\n")
        stop(local)
        for process in processes:
            if process.poll() is None and process.args[0].endswith("/factoryd"):
                stop(process)
        daemon(address)
        local = spawn("factory-runner", *local_args)
        check(prepare(stream["id"]) == first_workspace, "workspace identity changed after restart")
        check((first_path / "file.txt").read_text() == "stream A\n", "replay overwrote stream A")
        check((second_path / "file.txt").read_text() == "stream B\n", "stream B was modified")
        check(
            (repository / "file.txt").read_text() == "user changes\n",
            "source checkout was modified",
        )
        print("PASS two isolated Git worktrees; preparation after restart preserves dirty files")
    finally:
        for process in reversed(processes):
            stop(process)
        temporary.cleanup()


if __name__ == "__main__":
    main()
