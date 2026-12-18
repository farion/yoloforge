# Release c6fb89d7-6309-45a4-a255-bbf432525390

## Failure and repair

The retained tail ends during Android lint with `Release failed: Factory nicht
erreichbar`. That text comes from the runner's error handler, not Gradle. An
`update_release` transport error propagated out of the progress loop immediately;
dropping `Process` then killed the release process group. The tail does not
identify whether the connection failed or the former two-second request timeout
expired.

The runner now retries only transport/HTTP 5xx reporting failures, at most three
attempts inside a 30-second deadline (below the 45-second execution lease).
Ordinary report requests allow eight seconds on a busy build host. Permanent
errors still fail immediately; an exhausted reporting window still fails closed.
Continue, cancellation, and stop directives retain their existing handling.
The release script is never retried.

Each report retains one optional receipt ID and unchanged content across retries.
Migration 138 adds a nullable last-report receipt to the existing release row.
The receipt commits with the log append, so a response lost after commit cannot
duplicate the output on retry. Duplicate ongoing reports renew the lease and
observe current cancellation. Completed releases remain terminal. Older runners
can omit the receipt field. No historical run data is removed or rewritten by
the migration.

## Verification

- `.factory/validate.sh` passed, including 11 API tests; its existing 28-second
  watchdog and cache-independent checks are unchanged.
- Eight inert release/Play orchestration tests passed.
- Bash syntax checks passed for integration, release, deployment, and local-runner
  scripts; `git diff --check` passed.
- Added Rust tests for retry payload/receipt stability, transient recovery,
  bounded attempts, permanent errors, directives, optional wire compatibility,
  and receipt matching; extended the existing store fixture for duplicate output
  and cancellation. Cargo is absent in this workspace, so these Rust tests could
  not run locally. No database or test service was started.
- Full source/native/Android preflight, native platform/package CI, signed Android
  checks, and pre-publication package verification remain unchanged. The existing
  `.factory/release.json` contract is unchanged.

No live release, tag, upload, push, deployment, or restart was performed. Existing
run history and failed execution checkouts are preserved.
