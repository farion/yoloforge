# Original-detail image viewer

Android uses Telephoto 0.19.0 (`sub-sampling-image` and `zoomable`, Apache-2.0,
Copyright Saket Narayan). Its license is included in the application's assets
under `licenses/telephoto.txt`. Android's region decoder reads the original
temporary file until the viewer is disposed; no 2048-pixel substitute is used.
The viewer waits for the current region tiles instead of stretching Telephoto's
fit bitmap. At actual size it centers the source on the physical pixel grid and
snaps the origin back to that grid after a drag or fling.
GIF retains the previous first-frame behavior. Because Android cannot region-
decode GIF, that frame is converted asynchronously to lossless original-size PNG.
This conversion has a memory budget of the smaller of 64 MiB and one quarter of
the app heap; oversized GIF frames report a loading error rather than losing detail.

Desktop uses libvips' existing `autorot` and `dzsave` command-line tools, not a
custom image decoder or pyramid generator. They run in a cancellable background
worker. The finest PNG pyramid level preserves decoded original pixels. Only
visible tiles are uploaded, at most 128 MiB of tiles of at most 512 by 512 pixels.
Blank-tile omission is disabled to retain near-black details. A pan reuses the
overlapping tiles; zooming discards tiles from other levels before painting.
100% means one image pixel per physical display pixel, including HiDPI screens.
An exceptionally large viewport exceeding the budget reports an error instead
of substituting reduced detail; Fit or a smaller window remains available.
Fit centers the complete image without upscaling small originals.

## Desktop runtime

Workspace image links on both platforms read the version-checked original in
512 KiB chunks into a temporary file (256 MiB encoded-file budget), rather than
displaying the Runner's 1280-pixel thumbnail. Known PNG/JPEG/GIF/WebP links skip
that thumbnail decode entirely. Save/export continues to use the original-file
transport independently of preview budgets.

- Windows: package the dynamically linked, checksum-pinned libvips 8.19.0 web
  distribution using `python scripts/install-image-runtime.py <binaries>/vips`.
  The packaging script includes the complete upstream directory, including
  licenses. Do not remove its shared libraries or notices. Windows release builds
  also embed both tools and their DLLs in the GUI executable. If the external
  distribution is absent, the image worker extracts them into the private
  per-user `image-runtime` cache. No network access is needed at runtime.
  Every Windows build, including local debug builds, requires this runtime as
  build input and embeds it. Missing tools or the main DLL fail the build rather
  than producing an application with a broken viewer. For a local build, stage
  it outside the checkout. Cargo detects the pinned version under
  `%LOCALAPPDATA%\yoloforge-build` automatically. An explicit `YOLOFORGE_VIPS_HOME`
  overrides this location. Release bundles always use their own `vips` directory.

  ```powershell
  $version = (Get-Content scripts/libvips-version.txt -Raw).Trim()
  $vips = Join-Path $env:LOCALAPPDATA "yoloforge-build\vips-$version"
  # Install once; reuse this directory for subsequent builds.
  python scripts/install-image-runtime.py $vips
  cargo build --locked -p factory-gui
  ```

  An already running debug executable must be rebuilt and restarted to receive
  the embedded runtime; updating source files alone does not update that process.
- Linux: install the distribution's `libvips-tools` package.
- macOS: install `vips` using Homebrew. The existing GUI login-PATH mechanism
  also applies to the image runtime.
- For development or a custom distribution set `YOLOFORGE_VIPS_HOME` to the
  distribution directory containing `bin/vips` and `bin/vipsheader`.

libvips is LGPL-2.1-or-later: <https://github.com/libvips/libvips>.
Windows build configuration and dependency source references:
<https://github.com/libvips/build-win64-mxe/tree/v8.19.0>.
Corresponding libvips source:
<https://github.com/libvips/libvips/releases/tag/v8.19.0>.
Distributors must comply with the included licenses, provide corresponding
library sources as required, retain notices, and permit replacing the dynamic
libraries. YoloForge does not statically link libvips into its executable.

Preparation may use temporary disk storage (up to a 4 GiB working budget);
it is cancelled on close and removed by the worker. libvips cache is limited
to 16 MiB and concurrency to two. Individual decoder allocations and OS file
caches are additional to the tile budget. Each native operation has a 120-second
timeout. Errors leave Save and Close available and do not modify attachments
or drafts. No Factory service or network request is needed to decode an image.

## Headless regression checks

- Desktop: `cargo test --locked -p factory-gui -- image_viewer`; also run
  `file_preview_`, `image_preview_stays_above` and
  `thumbnail_respects_the_renderer_texture_limit`.
- Desktop framebuffer comparison (isolated SDL offscreen OpenGL, Linux):
  `SDL_VIDEODRIVER=offscreen cargo test --locked -p factory-gui -- image_viewer_framebuffer --ignored`.
  This compares the rendered RGB values at 100% and 200% to an odd-sized
  9217 × 1025 source at 1.5 physical pixels per point.
- Windows: the existing `scripts/test-gui-windows.ps1` accepts these filters
  and `-CheckAllTargets`. Install the image runtime as described above.
  Only custom locations need `YOLOFORGE_VIPS_HOME`. Unit tests start no SDL window.
- Android: `:app:testDebugUnitTest --tests '*ImageOriginalRepositoryTest'
  --tests '*ImageViewerComposeTest' --tests '*WorkspaceImagePolicyTest'`.
  Compile both test targets and run `:app:lintDebug` as well.
- Android's native-graphics Compose test compares the rendered viewport with
  the original PNG after Fit → 100%, then checks single-pixel line detail after
  a fractional drag and pinch. Decoder tests also check PNG and GIF beyond 8192.
  No emulator or user GUI is needed.
- Run the source gate under Linux with its temporary fixtures on a filesystem
  supporting Unix permissions, for example in WSL:
  `TMPDIR=/tmp TEMP=/tmp TMP=/tmp python3 scripts/preflight.py --scope source`.
  The sources stay in the assigned worktree; no checkout copy is needed.
  Existing signing tests require modes 0600/0700. Pointing the fixture directory
  at WSL's default NTFS mount exposes 0777 and cannot satisfy that gate.
