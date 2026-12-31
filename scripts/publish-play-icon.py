#!/usr/bin/env python3
"""Publish only the Play listing icon; uv run --with google-auth --with requests."""

import argparse
import hashlib
import os
from pathlib import Path

from google.auth.transport.requests import AuthorizedSession
from google.oauth2 import service_account

ROOT = Path(__file__).resolve().parents[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--key",
        type=Path,
        default=Path(
            os.environ.get(
                "YOLOFORGE_PLAY_SERVICE_ACCOUNT_JSON", str(ROOT / "yoloforge-publishing.json")
            )
        ),
    )
    args = parser.parse_args()
    icon = ROOT / "android/fastlane/metadata/android/de-DE/images/icon.png"
    credentials = service_account.Credentials.from_service_account_file(
        str(args.key), scopes=["https://www.googleapis.com/auth/androidpublisher"]
    )
    session = AuthorizedSession(credentials)
    base = "https://androidpublisher.googleapis.com/androidpublisher/v3/applications/com.trigonmedia.yoloforge"

    def checked(response):
        if not response.ok:
            raise RuntimeError(
                f"Google Play HTTP {response.status_code}: "
                + response.json().get("error", {}).get("message", "Request failed")
            )
        return response.json() if response.content else {}

    edit = checked(session.post(f"{base}/edits", json={}, timeout=60))["id"]
    committed = False
    try:
        listings = checked(session.get(f"{base}/edits/{edit}/listings", timeout=60))
        languages = [entry["language"] for entry in listings.get("listings", [])]
        if not languages:
            raise RuntimeError("No existing store listing; create a listing in Play Console first")
        for language in languages:
            endpoint = f"{base}/edits/{edit}/listings/{language}/icon"
            checked(session.delete(endpoint, timeout=60))
            upload = endpoint.replace(
                "googleapis.com/androidpublisher/", "googleapis.com/upload/androidpublisher/"
            )
            result = checked(
                session.post(
                    upload,
                    params={"uploadType": "media"},
                    data=icon.read_bytes(),
                    headers={"Content-Type": "image/png"},
                    timeout=120,
                )
            )
            if not result.get("image", {}).get("id"):
                raise RuntimeError(f"Google Play returned no image for {language}")
            print(f"Store icon uploaded: {language}", flush=True)
        checked(session.post(f"{base}/edits/{edit}:validate", timeout=60))
        checked(session.post(f"{base}/edits/{edit}:commit", timeout=60))
        committed = True
        print("Store icon committed for: " + ", ".join(languages), flush=True)
        verify = checked(session.post(f"{base}/edits", json={}, timeout=60))["id"]
        try:
            digest = hashlib.sha256(icon.read_bytes()).hexdigest()
            for language in languages:
                images = checked(
                    session.get(f"{base}/edits/{verify}/listings/{language}/icon", timeout=60)
                )
                if not any(
                    image.get("sha256", "").lower() == digest for image in images.get("images", [])
                ):
                    raise RuntimeError(f"Stored icon checksum differs for {language}")
                print(f"Stored icon verified: {language}", flush=True)
        finally:
            session.delete(f"{base}/edits/{verify}", timeout=60)
    finally:
        if not committed:
            session.delete(f"{base}/edits/{edit}", timeout=60)


if __name__ == "__main__":
    main()
