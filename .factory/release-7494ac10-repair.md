# Release 7494ac10-e7f9-4d3d-9a6a-1372894aa0c8: missing fastlane

The release with all three deployment targets selected stopped at the initial
tool check: `Auf diesem Runner fehlt fastlane.` No release was retried and no
run history was changed.

Play publishing now uses the Android Publisher API and the existing service
account input instead of requiring a global Ruby/fastlane installation. Only
Play releases create a temporary Python environment with pinned direct
dependencies, checked before release preparation. Setup errors abort before
versioning/tagging. The existing EXIT trap removes tools and credential files.

The publisher uploads only the signed AAB, sets the internal track to completed,
validates the edit, and commits it. Failed requests stop publication and attempt
edit cleanup without masking the original failure. Store metadata is untouched.
`.factory/release.json`, release proofs, builds, tests, platform CI and package
checks remain unchanged. The new offline regressions join the full source gate.

Verification:

- `python3 scripts/test-play-release.py`: 6 tests passed, including setup
  success/failure on new and resumed releases, non-Play selection, every API
  failure stage, missing artifacts and invalid upload responses. All network,
  release preparation and gate operations used inert fixtures.
- `python3 scripts/test-preflight.py`: 27 tests passed.
- `bash -n .factory/release.sh .factory/validate.sh`: passed.
- `bash .factory/validate.sh`: passed, including 11 API tests; the existing
  28-second process-tree watchdog still bounds the 30-second integration gate.

No services, downloads, uploads, deployments, tags, pushes or live releases were
started. Full Rust/Android/platform builds were not run for this tooling-only
repair; their release/CI checks were preserved.
