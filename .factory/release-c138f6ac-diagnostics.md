# Release c138f6ac-98fe-43fe-99e2-fcde3bfa6237

Candidate: `c3a9ed70493031ce5846414d1df7c4dc0675b333`.
Targets: Play internal and rs9tm; local runner disabled.

## Evidence and scope

The supplied release tail reports failure of the multi-package
`cargo test --locked --no-fail-fast ... --all-targets` command. Later factoryd,
Node and Android partitions succeeded. The tail contains neither the failed
test name nor its assertion/compiler diagnostic. The full log remains in the
original run history; that release is not present in the workspace's local
history database. Cargo/rustc are not installed in this maintenance environment.
No product change is justified by the available output.

## Tooling repair

`scripts/preflight.py` previously streamed diagnostics only when each command
ran, then printed only command names after all remaining partitions. This
buried the native failure behind later successful checks in the release tail.
The final summary now repeats exit codes and bounded diagnostic excerpts,
including early Rust panics, compiler errors and failing-test summaries.
Non-Cargo failures retain a diagnostic tail, including missing executables.
Original streamed output is preserved.

Every check still runs exactly once and all failures still return failure.
Zero-passing-test protection and exact-commit release-proof handling remain
intact. The original native Cargo failure still blocks release; this commit
repairs its reporting, not an asserted product cause.

The 28-second process-tree watchdog and 30-second integration budget are
unchanged. Full native/Android test and build checks, the four-platform CI
matrix, package checks and publication dependencies are unchanged.
`.factory/release.json` is unchanged.

## Verification

- `python3 scripts/test-preflight.py`: 30 tests passed, including new inert
  fixtures for early native failure followed by Android success, ordinary
  success, empty Rust test selection, startup failure and bounded excerpts.
  Existing fixtures verify failed release checks cannot produce a release proof.
- `bash .factory/validate.sh`: passed, including 11 API tests.
- No live release, test services, downloads, uploads, deployments, tags or pushes.
- Original release history was not modified and the release was not retried.
