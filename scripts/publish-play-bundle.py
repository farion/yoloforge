#!/usr/bin/env python3
"""Publish a verified AAB to Play internal testing, without changing store metadata."""

import argparse
from pathlib import Path

BASE = "https://androidpublisher.googleapis.com/androidpublisher/v3/applications/com.trigonmedia.yoloforge"
UPLOAD = BASE.replace("googleapis.com/androidpublisher/", "googleapis.com/upload/androidpublisher/")


def checked(response):
    response.raise_for_status()
    return response.json() if response.content else {}


def publish(session, bundle):
    # Open before creating an edit: missing artifacts must not mutate Play.
    with bundle.open("rb") as stream:
        edit = checked(session.post(f"{BASE}/edits", json={}, timeout=60))["id"]
        committed = False
        try:
            result = checked(
                session.post(
                    f"{UPLOAD}/edits/{edit}/bundles",
                    params={"uploadType": "media"},
                    data=stream,
                    headers={"Content-Type": "application/octet-stream"},
                    timeout=600,
                )
            )
            version = result["versionCode"]
            if not str(version).isdigit() or int(version) <= 0:
                raise ValueError("Google Play returned an invalid bundle versionCode")
            checked(
                session.put(
                    f"{BASE}/edits/{edit}/tracks/internal",
                    json={
                        "track": "internal",
                        "releases": [{"versionCodes": [str(version)], "status": "completed"}],
                    },
                    timeout=60,
                )
            )
            checked(session.post(f"{BASE}/edits/{edit}:validate", timeout=60))
            checked(session.post(f"{BASE}/edits/{edit}:commit", timeout=60))
            committed = True
        finally:
            if not committed:
                # Best effort only; cleanup must not hide the original error.
                try:
                    session.delete(f"{BASE}/edits/{edit}", timeout=60).raise_for_status()
                except Exception:
                    pass


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--key", required=True, type=Path)
    parser.add_argument("--aab", required=True, type=Path)
    args = parser.parse_args()
    from google.auth.transport.requests import AuthorizedSession
    from google.oauth2 import service_account

    credentials = service_account.Credentials.from_service_account_file(
        str(args.key), scopes=["https://www.googleapis.com/auth/androidpublisher"]
    )
    with AuthorizedSession(credentials) as session:
        publish(session, args.aab)


if __name__ == "__main__":
    main()
