# Interactive GLB preview

Local OpenCode `.glb` links use the existing file-preview endpoint and its
authorization/worktree checks. Desktop opens the existing preview dialog;
Android opens a full-screen model viewer after the initial file lookup.
Other file types retain their existing preview selection.

For GLB and image links, right-click on desktop or long-press on Android
to open the original in the default application or save a copy. Both viewers
also offer **Open externally**. The Runner path is never used as a local OS
command: the client downloads the version-checked original to temporary storage.
Desktop keeps the copy until the application exits; Android grants read-only
access through FileProvider.

- Desktop: three-d 0.19 with three-d-asset 0.10, using the window's native SDL
  OpenGL context. Drag to orbit, right/middle drag to pan, wheel to zoom.
- Android: Google Filament 1.75.1 (`ModelViewer` and its gesture controller).
  One finger orbits, two fingers pan, pinching zooms. This version is compatible
  with the project's Kotlin toolchain; newer releases requiring Kotlin 2.4
  cannot be used with the current compiler.
- Both views center/fit the model automatically and offer **Reset view**.
  Closing releases the viewer's GPU resources; Android pauses rendering with
  the dialog lifecycle.

The original is transferred through the same version-checked, chunked download
used by Save/Share. Model loading is limited to 64 MiB; the original download
has no new size restriction. Only self-contained GLBs are previewed: model
references cannot trigger filesystem reads or additional network requests.
Transfer, parse and graphics-initialization failures remain visible in the
preview, with the original-file actions still available.

## Focused regression checks

```sh
python3 scripts/preflight.py
cargo check --locked -p factory-gui --all-targets
cargo test --locked -p factory-gui --bin yoloforge-gui file_preview
SDL_VIDEODRIVER=offscreen cargo test --locked -p factory-gui \
  --bin yoloforge-gui glb_ -- --include-ignored --test-threads=1
```

The offscreen test renders an actual GLB, checks colored pixels, injects egui
mouse events, and verifies orbit/pan/zoom/reset through the native GL callback.
It requires SDL's offscreen driver and a working software or hardware OpenGL
implementation; it does not launch a user GUI or a Factory service.

From `android/`, with `ANDROID_HOME` pointing at the installed SDK:

```sh
./gradlew :app:lintDebug :app:testDebugUnitTest \
  --tests '*GlbPreviewComposeTest' --tests '*GlbPreviewPolicyTest' \
  --tests '*OutputDialogPolicyTest' --tests '*OpenCodeFileTargetTest'
ANDROID_SERIAL=<isolated-test-device> ./gradlew -PisolatedAndroidSmoke \
  :app:connectedDebugAndroidTest \
  -Pandroid.testInstrumentationRunnerArguments.class=dev.yoloforge.mobile.GlbTouchTest
```

`GlbTouchTest` checks the presented screen, real Android one/two-finger event
dispatch, camera reset, and malformed-GLB error handling with download retained.
The isolated smoke application ID keeps installation separate from the user's
application. For software-emulated graphics, use the emulator's `swangle`
backend; the direct SwiftShader backend crashed in the installed emulator.
