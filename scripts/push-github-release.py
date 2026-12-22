#!/usr/bin/env python3
"""Push only the verified release commit and tag to YoloForge's GitHub repository."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile


REPOSITORY = "https://github.com/farion/yoloforge.git"


def push_release(commit, tag, tag_object):
    if not all(re.fullmatch(r"[0-9a-f]{40}|[0-9a-f]{64}", oid)
               for oid in (commit, tag_object)):
        raise ValueError("Release-Commit und Tag-Objekt müssen vollständige Git-Objekt-IDs sein.")
    if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag):
        raise ValueError("Release-Tag im Format vX.Y.Z angeben.")
    username = os.environ.pop("FACTORY_INPUT_GITHUB_USERNAME", "")
    token = os.environ.pop("FACTORY_INPUT_GITHUB_TOKEN", "")
    if not username or not token:
        raise ValueError("Factory-Wert GITHUB_USERNAME und Secret GITHUB_TOKEN erforderlich.")
    if any(character in username + token for character in "\r\n\0"):
        raise ValueError("GitHub-Zugangsdaten dürfen keine Zeilenumbrüche oder NUL enthalten.")

    # Never inherit credentials or tracing into preflight, Git or hooks.
    env = dict(os.environ)
    for key in list(env):
        if key.startswith("GIT_TRACE") or key == "GIT_CURL_VERBOSE":
            env[key] = "0"
    subprocess.run([sys.executable, "scripts/preflight.py", "--commit", commit],
                   env=env, check=True)
    with tempfile.TemporaryDirectory(prefix="yoloforge-github-") as raw:
        directory = Path(raw)
        credentials = directory / "credentials.json"
        credentials.write_text(json.dumps({"username": username, "token": token}))
        credentials.chmod(0o600)
        # Git invokes this helper, not a credential-bearing command line.
        askpass = directory / "askpass"
        askpass.write_text(
            "#!/bin/sh\n"
            'case "$1" in\n'
            '  *Username*) field=username ;;\n'
            '  *Password*) field=token ;;\n'
            '  *) exit 1 ;;\n'
            "esac\n"
            'exec "$YOLOFORGE_ASKPASS_PYTHON" -c '
            "'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "
            '"$YOLOFORGE_ASKPASS_FILE" "$field"\n'
        )
        askpass.chmod(0o700)
        env.update(GIT_ASKPASS=str(askpass), GIT_TERMINAL_PROMPT="0", LC_ALL="C",
                   YOLOFORGE_ASKPASS_FILE=str(credentials),
                   YOLOFORGE_ASKPASS_PYTHON=sys.executable)
        print(f"GitHub-Push: Release {tag} → farion/yoloforge (main und Tag)", flush=True)
        subprocess.run(
            ["git", "-c", "credential.helper=", "-c", "credential.username=",
             "push", "--atomic", REPOSITORY,
             f"{commit}:refs/heads/main", f"{tag_object}:refs/tags/{tag}"],
            env=env, check=True,
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--tag-object", required=True)
    args = parser.parse_args()
    try:
        push_release(args.commit, args.tag, args.tag_object)
    except ValueError as error:
        parser.exit(1, f"{error}\n")
    except subprocess.CalledProcessError as error:
        parser.exit(1, f"GitHub-Push abgebrochen: {error.cmd[0]} fehlgeschlagen (Exit {error.returncode}).\n")


if __name__ == "__main__":
    main()
