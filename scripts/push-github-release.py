#!/usr/bin/env python3
"""Reconcile release sources with GitHub, then push only the verified commit/tag."""
import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile


REPOSITORY = "https://github.com/farion/yoloforge.git"


@contextmanager
def github_git():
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
    with tempfile.TemporaryDirectory(prefix="yoloforge-github-") as raw:
        directory = Path(raw)
        credentials = directory / "credentials.json"
        credentials.write_text(json.dumps({"username": username, "token": token}))
        credentials.chmod(0o600)
        # Git invokes this helper, not a credential-bearing command line.
        helper = directory / "credential-helper"
        helper.write_text(
            "#!/bin/sh\n"
            '[ "$1" = get ] || exit 0\n'
            'exec "$YOLOFORGE_GITHUB_PYTHON" -c '
            "'import json,sys; c=json.load(open(sys.argv[1])); "
            'print("username=" + c["username"]); print("password=" + c["token"])\' '
            '"$YOLOFORGE_GITHUB_CREDENTIALS"\n'
        )
        helper.chmod(0o700)
        env.update(GIT_ASKPASS="/bin/false", GIT_TERMINAL_PROMPT="0",
                   YOLOFORGE_GITHUB_CREDENTIALS=str(credentials),
                   YOLOFORGE_GITHUB_PYTHON=sys.executable)
        yield ["git", "-c", "credential.helper=", "-c",
               "credential.helper=!" + shlex.quote(str(helper))], env


def prepare_release():
    """Reconcile the private release checkout before choosing/building a version."""
    with github_git() as (git, env):
        # Fetch main explicitly; tag fetching must not replace its FETCH_HEAD.
        subprocess.run([*git, "fetch", "--no-tags", REPOSITORY, "refs/heads/main"],
                       env=env, check=True)
        local_tags = subprocess.run(
            [*git, "for-each-ref", "--format=%(refname)", "refs/tags/"],
            env=env, check=True, capture_output=True, text=True,
        ).stdout.splitlines()
        # Existing tags reserve their version regardless of which repository
        # created them. Native negative refspecs exclude them from the fetch,
        # including annotated tags with different tag objects. Import every
        # missing remote tag so version selection sees both repositories.
        # stdin avoids command-line size limits for long release histories.
        refspecs = ["refs/tags/*:refs/tags/*", *("^" + tag for tag in local_tags)]
        subprocess.run([*git, "fetch", "--no-tags", "--no-write-fetch-head",
                        "--stdin", REPOSITORY], env=env, check=True, text=True,
                       input="\n".join(refspecs) + "\n")
        # Native Git handles fast-forward and divergent histories. Conflicts stop
        # here, before any version commit, release gate, tag or publication.
        subprocess.run([*git, "merge", "--no-edit", "--no-stat", "FETCH_HEAD"],
                       env=env, check=True)


def push_release(commit, tag, tag_object):
    if not all(re.fullmatch(r"[0-9a-f]{40}|[0-9a-f]{64}", oid)
               for oid in (commit, tag_object)):
        raise ValueError("Release-Commit und Tag-Objekt müssen vollständige Git-Objekt-IDs sein.")
    if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag):
        raise ValueError("Release-Tag im Format vX.Y.Z angeben.")
    with github_git() as (git, env):
        subprocess.run([sys.executable, "scripts/preflight.py", "--commit", commit],
                       env=env, check=True)
        print(f"GitHub-Push: Release {tag} → farion/yoloforge (main und Tag)", flush=True)
        subprocess.run(
            [*git, "push", "--atomic", REPOSITORY,
             f"{commit}:refs/heads/main", f"{tag_object}:refs/tags/{tag}"],
            env=env, check=True,
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--prepare", action="store_true",
                        help="Fetch GitHub main/tags and merge before release preparation")
    parser.add_argument("--commit")
    parser.add_argument("--tag")
    parser.add_argument("--tag-object")
    args = parser.parse_args()
    if args.prepare and any((args.commit, args.tag, args.tag_object)):
        parser.error("--prepare nicht mit Release-Objekten kombinieren.")
    if not args.prepare and not all((args.commit, args.tag, args.tag_object)):
        parser.error("--commit, --tag und --tag-object sind zum Push erforderlich.")
    try:
        if args.prepare:
            prepare_release()
        else:
            push_release(args.commit, args.tag, args.tag_object)
    except ValueError as error:
        parser.exit(1, f"{error}\n")
    except subprocess.CalledProcessError as error:
        parser.exit(1, f"GitHub-Push abgebrochen: {error.cmd[0]} fehlgeschlagen (Exit {error.returncode}).\n")


if __name__ == "__main__":
    main()
