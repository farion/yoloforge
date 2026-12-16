# YoloForge application icons

Canonical sources:

- `yolosquarelogo.png`: transparent logo for desktop windows, executable
  resources, Linux launchers and the macOS app bundle.
- `yoloforgelogoopaque.png`: logo with background for Google Play.

Regenerate the checked-in platform formats with:

```sh
uv run --with pillow python scripts/generate-app-icons.py
python3 scripts/test-app-icons.py
```

Normal builds need no Pillow or image conversion tools. The source preflight
checks the source/output hashes, ICO sizes, ICNS structure and opaque 512×512
Play icon. Native package tests check that Windows executables contain icons.

Windows embeds the multi-resolution ICO into GUI, Runner, Factory and CLI
executables. SDL sets the desktop window icon; Linux uses the matching
`yoloforge` application ID and desktop entry. The macOS GUI bundle references
`YoloForge.icns`. CLI-only services on Linux/macOS have no launcher or Dock icon.
The existing Android home-screen/adaptive icons are intentionally unchanged.

## Google Play

Play uses a separate store-listing icon, not the launcher icon from the AAB.
The generated store icon is in
`android/fastlane/metadata/android/de-DE/images/icon.png`. Factory's Play release
uploads it along with the bundle, without changing screenshots or listing text.

To update only the icon for every existing listing language:

```sh
uv run --with google-auth --with requests python scripts/publish-play-icon.py \
  --key yoloforge-publishing.json
```

The service account needs Play Console permission to manage the store listing
in addition to its internal-testing release permission. An icon upload alone
does not publish the change: the edit must also validate and commit. The script
then checks the stored image checksum in a new edit. No track, release,
screenshots or listing text is changed.
