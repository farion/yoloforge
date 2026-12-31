#!/usr/bin/env python3
"""Android UI against isolated Rust Factory: key sign-in, notifications, answer and prompt. No models."""

import argparse
import base64
import difflib
import hashlib
import json
import os
import sqlite3
import struct
from pathlib import Path
from cargo_paths import profile_dir
from factory_smoke import listening_address, seed_android_fixture_model
import subprocess
import tempfile
import threading
import time
import urllib.request
import uuid
import zlib

root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument(
    "--serial", required=True, help="Dedicated Android emulator/device; app test storage is reset"
)
mode = parser.add_mutually_exclusive_group()
mode.add_argument(
    "--sign-in-only",
    action="store_true",
    help="Exercise access keys without runner, question or archive fixtures",
)
mode.add_argument(
    "--project-management",
    action="store_true",
    help="Exercise the project dropdown and project management without runner fixtures",
)
mode.add_argument(
    "--parity",
    action="store_true",
    help="Exercise releases, draft editing and compact confirmation without runner fixtures",
)
mode.add_argument(
    "--remaining-parity",
    action="store_true",
    help="Exercise real draft lock expiry and release dispatch to a simulated runner",
)
args = parser.parse_args()
output = root / "android/app/build/outputs/apk"
app = json.loads((output / "debug/output-metadata.json").read_text())["applicationId"]
test_app = json.loads((output / "androidTest/debug/output-metadata.json").read_text())[
    "applicationId"
]
if args.remaining_parity and not app.endswith(".smoke"):
    parser.error(
        "Build the isolated debug APKs with -PisolatedAndroidSmoke before running --remaining-parity"
    )
Path("/tmp/opencode").mkdir(mode=0o700, parents=True, exist_ok=True)
directory = Path(tempfile.mkdtemp(prefix="yf-android-api-", dir="/tmp/opencode"))
env = {**os.environ, "FACTORY_TOKEN": uuid.uuid4().hex * 2}
env.pop("FACTORY_TOKEN_FILE", None)
server = subprocess.Popen(
    [
        str(profile_dir(root=root) / "factoryd"),
        "--listen",
        "127.0.0.1:0",
        "--database",
        str(directory / "db"),
    ],
    env=env,
    stdout=subprocess.PIPE,
    stderr=subprocess.STDOUT,
    text=True,
)
adb = ["adb", "-s", args.serial]
port = None
stop = threading.Event()
listener = None
try:
    endpoint = "http://" + listening_address(server)
    port = endpoint.rsplit(":", 1)[1]

    def rid():
        return str(uuid.uuid4())

    def api(method, path, body=None, registration=None):
        headers = {
            "Authorization": "Bearer " + env["FACTORY_TOKEN"],
            "x-factory-protocol": "2",
            "Content-Type": "application/json",
        }
        if registration:
            headers["x-factory-runner-registration"] = registration
        req = urllib.request.Request(
            endpoint + path,
            headers=headers,
            method=method,
            data=None if body is None else json.dumps(body).encode(),
        )
        return json.load(urllib.request.urlopen(req, timeout=10))

    def chunk(kind, data):
        return (
            struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
        )

    logo = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", 128, 128, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress((b"\0" + b"\x36\x8b\xe7\xff" * 128) * 128))
        + chunk(b"IEND", b"")
    )
    project = api(
        "POST",
        "/v1/projects",
        {
            "request_id": rid(),
            "name": "Android acceptance",
            "repository": "/unused",
            "base_branch": "main",
            "logo": {"png_base64": base64.b64encode(logo).decode()},
        },
    )
    extra = []
    if args.remaining_parity:
        project_id = project["id"]
        runner = rid()
        registration = api(
            "POST",
            "/v1/runners/register",
            {
                "id": runner,
                "instance_id": rid(),
                "name": "Capture-only fixture",
                "location": "local",
                "version": "test",
                "capabilities": ["project-releases-v1"],
                "opencode": {"status": "not_configured"},
            },
        )["registration_id"]
        checkout = {"project": project_id, "branch": "main", "path": "/synthetic-not-a-checkout"}
        # Use the normal transactional writer, not a legacy JSON database edit.
        # Mapping alone creates neither a Git checkout nor an execution.
        project = api(
            "PATCH",
            "/v1/projects/" + project_id,
            {
                "request_id": rid(),
                "expected_revision": project["revision"],
                "repository": checkout["path"],
                "runner_mapping": {"runner": runner},
            },
        )
        definition = {
            "script": "a" * 40,
            "manifest_blob": "b" * 40,
            "manifest": {
                "runner_selection": True,
                "attributes": [
                    {
                        "key": "PUBLISH",
                        "label": "Publizieren",
                        "kind": "checkbox",
                        "required": True,
                        "default": None,
                        "options": [],
                    },
                    {
                        "key": "COUNT",
                        "label": "Anzahl",
                        "kind": "number",
                        "required": True,
                        "default": None,
                        "options": [],
                    },
                    {
                        "key": "NOTE",
                        "label": "Testnotiz",
                        "kind": "text",
                        "required": True,
                        "default": None,
                        "options": [],
                    },
                ],
            },
        }
        release_path = "/v1/projects/" + project_id + "/releases"
        runner_path = "/v1/runners/" + runner + "/releases/"
        jobs = []

        def capture():
            while not stop.is_set():
                job = api(
                    "POST",
                    runner_path + "listen",
                    [
                        {
                            "checkout": checkout,
                            "configuration": {"state": "ready", "definition": definition},
                        }
                    ],
                    registration,
                )
                if job is None:
                    continue
                jobs.append(job)
                api(
                    "POST",
                    runner_path + job["run"]["id"],
                    {
                        "log": "SIMULATED: no script executed\n",
                        "checkout": None,
                        "finish": "succeeded",
                    },
                    registration,
                )
                return

        listener = threading.Thread(target=capture, daemon=True)
        listener.start()
        ticket = api(
            "POST",
            "/v1/tasks/submit",
            {
                "task": {
                    "request_id": rid(),
                    "id": None,
                    "expected_revision": 0,
                    "project_id": project_id,
                    "prompt": "Draft lock fixture",
                    "images": [],
                },
                "draft": True,
            },
        )
        task_path = "/v1/tasks/" + ticket["id"]
        held = api(
            "POST",
            task_path + "/edit",
            {"request_id": rid(), "expected_revision": ticket["revision"]},
        )
        with sqlite3.connect(directory / "db") as db:
            (expires,) = db.execute(
                "SELECT expires_ms FROM task_edits WHERE ticket_id=?", (ticket["id"],)
            ).fetchone()
        assert 55_000 < expires - int(time.time() * 1000) <= 60_000
        extra = ["-e", "draftFixtureId", ticket["id"], "-e", "draftExpiresMs", str(expires)]

        def snapshot_projection():
            snapshot = api("GET", "/v1/snapshot")
            draft = next(t for t in snapshot["tickets"] if t["id"] == ticket["id"])
            return {
                "draft": {k: draft[k] for k in ("id", "draft", "revision", "prompt", "status")},
                "release_history": api("GET", release_path)["history"],
                "commands": len(snapshot["commands"]),
            }

        (directory / "snapshot-before.json").write_text(
            json.dumps(snapshot_projection(), indent=2, sort_keys=True) + "\n"
        )
    elif not (args.sign_in_only or args.project_management or args.parity):
        seed_android_fixture_model(directory / "db")
        api(
            "PATCH",
            "/v1/projects/" + project["id"] + "/profile",
            {
                "request_id": rid(),
                "expected_revision": 1,
                "profile": {
                    "toolchain": "",
                    "start_command": "",
                    "test_command": "",
                    "provider_id": "test",
                    "model_id": "test",
                },
            },
        )
        runner = rid()
        registration = api(
            "POST",
            "/v1/runners/register",
            {
                "id": runner,
                "instance_id": rid(),
                "name": "Android fixture",
                "location": "local",
                "version": "test",
                "capabilities": ["container-freeze-v1"],
                "opencode": {"status": "not_configured"},
            },
        )["registration_id"]
        stream = api(
            "POST",
            "/v1/streams",
            {
                "request_id": rid(),
                "project_id": project["id"],
                "goal": "Android UI acceptance",
                "runner_id": runner,
                "ticket_ids": [],
            },
        )
        prefix = "/v1/runners/" + runner + "/commands/"
        prep = api(
            "POST",
            "/v1/streams/" + stream["id"] + "/commands",
            {"request_id": rid(), "expected_revision": 1, "kind": "prepare_workspace"},
        )
        api(
            "POST",
            prefix + prep["id"] + "/ack",
            {"request_id": rid(), "ownership_epoch": 1},
            registration,
        )
        api(
            "POST",
            prefix + prep["id"] + "/result",
            {
                "request_id": rid(),
                "ownership_epoch": 1,
                "result": {
                    "workspace": {
                        "path": "/unused",
                        "branch": stream["branch"],
                        "base_commit": "a" * 40,
                    }
                },
            },
            registration,
        )
        command = api(
            "POST",
            "/v1/streams/" + stream["id"] + "/commands",
            {
                "request_id": rid(),
                "expected_revision": 4,
                "kind": "run_agent",
                "prompt": "Synthetic question; no model execution",
            },
        )
        api(
            "POST",
            prefix + command["id"] + "/ack",
            {"request_id": rid(), "ownership_epoch": 1},
            registration,
        )
        session = "ses_factory_" + command["id"].replace("-", "")
        data = b"\x00\xffAndroid archive proof"
        attachment = {
            "uri": "file:///unused/proof.bin",
            "name": "proof.bin",
            "mime": "application/octet-stream",
            "status": "captured",
            "sha256": hashlib.sha256(data).hexdigest(),
            "data": base64.b64encode(data).decode(),
        }
        api(
            "PUT",
            prefix + command["id"] + "/archive",
            {
                "ownership_epoch": 1,
                "batch": {
                    "session_id": session,
                    "revision": 1,
                    "captured_unix_ms": 1,
                    "final_scan_complete": False,
                    "messages": [
                        {
                            "id": "msg_android_archive",
                            "text": "Android archive proof",
                            "__yoloforge_files_v1": [attachment],
                        }
                    ],
                },
            },
            registration,
        )
        api(
            "POST",
            prefix + command["id"] + "/questions",
            {
                "ownership_epoch": 1,
                "questions": [
                    {
                        "external_id": "android_name",
                        "kind": "form",
                        "payload": {
                            "id": "android_name",
                            "sessionID": session,
                            "title": "Name eingeben",
                            "fields": [{"key": "name", "type": "string", "required": True}],
                        },
                    }
                ],
            },
            registration,
        )
    key = api("POST", "/v1/devices", {"name": "Android acceptance", "role": "operator"})["token"]
    for apk in ["debug/app-debug.apk", "androidTest/debug/app-debug-androidTest.apk"]:
        subprocess.run(adb + ["install", "-r", str(output / apk)], check=True)
    subprocess.run(
        adb + ["shell", "pm", "grant", app, "android.permission.POST_NOTIFICATIONS"],
        check=True,
        capture_output=True,
    )
    if int(subprocess.check_output(adb + ["shell", "getprop", "ro.build.version.sdk"])) >= 37:
        subprocess.run(
            adb + ["shell", "pm", "grant", app, "android.permission.ACCESS_LOCAL_NETWORK"],
            check=True,
            capture_output=True,
        )
    subprocess.run(adb + ["reverse", "tcp:" + port, "tcp:" + port], check=True, capture_output=True)
    test = (
        "validKeySignsInAndInvalidKeyIsNotSaved"
        if args.sign_in_only
        else "projectOverlayAndManagementAgainstRustServer"
        if args.project_management
        else "draftAndReleaseScreensAgainstRustServer"
        if args.parity
        else "draftLockAndConfirmedReleaseAgainstRustServer"
        if args.remaining_parity
        else "accessKeyNotificationQuestionAndPromptAgainstRustServer"
    )
    result = subprocess.run(
        adb
        + [
            "shell",
            "am",
            "instrument",
            "-w",
            "-e",
            "class",
            "dev.yoloforge.mobile.AppFlowTest#" + test,
            "-e",
            "factoryEndpoint",
            "http://127.0.0.1:" + port,
            "-e",
            "factoryKey",
            key,
        ]
        + extra
        + [test_app + "/androidx.test.runner.AndroidJUnitRunner"],
        capture_output=True,
        text=True,
        timeout=150,
    )
    print(result.stdout)
    result.check_returncode()
    assert "OK (1 test)" in result.stdout, "Android UI acceptance failed"
    if args.remaining_parity:
        assert (
            len(jobs) == 1
            and jobs[0]["definition"] == definition
            and jobs[0]["checkout"] == checkout
        ), jobs
        run = jobs[0]["run"]
        assert run["runner"] == runner and run["attributes"] == {
            "PUBLISH": False,
            "COUNT": 0,
            "NOTE": "Android confirmation fixture",
        }, run
        assert (
            type(run["attributes"]["PUBLISH"]) is bool and type(run["attributes"]["COUNT"]) is int
        )
        after = snapshot_projection()
        assert (
            after["commands"] == 0
            and len(after["release_history"]) == 1
            and after["release_history"][0]["status"] == "succeeded"
        ), after
        assert (
            after["draft"]["revision"] == held["ticket"]["revision"] + 2
            and after["draft"]["draft"]
            and after["draft"]["prompt"] == "Android after lock expiry"
        ), after
        (directory / "snapshot-after.json").write_text(
            json.dumps(after, indent=2, sort_keys=True) + "\n"
        )
        (directory / "snapshot.diff").write_text(
            "".join(
                difflib.unified_diff(
                    (directory / "snapshot-before.json").read_text().splitlines(keepends=True),
                    (directory / "snapshot-after.json").read_text().splitlines(keepends=True),
                    "snapshot-before.json",
                    "snapshot-after.json",
                )
            )
        )
        (directory / "captured-job.json").write_text(
            json.dumps(jobs[0], indent=2, sort_keys=True) + "\n"
        )
    checks = (
        "valid and invalid keys"
        if args.sign_in_only
        else "project overlay, pause, resume"
        if args.project_management
        else "release overview, draft edit and compact confirmation"
        if args.parity
        else "draft lock expiry, release confirmation and capture-only simulated dispatch"
        if args.remaining_parity
        else "key sign-in, question notification, typed answer, prompt"
    )
    print("PASS Android UI -> real Rust API:", checks, "; evidence:", directory)
finally:
    stop.set()
    if listener:
        listener.join(timeout=4)
    if port:
        subprocess.run(adb + ["reverse", "--remove", "tcp:" + port], capture_output=True)
    server.terminate()
    server.wait(timeout=10)
