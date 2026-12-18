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

## Follow-up: align the actual execution lease

The retry repair above assumed a 45-second execution lease, but `save()` still
renewed progress reports for only seven seconds. Only the GitHub step claim used
45 seconds. Consequently a single eight-second reporting request could outlive
the renewed lease, and the next retry would receive `Stop` instead of recovering.

The execution lease is now 45 seconds for both ordinary renewals (including
duplicate receipts) and GitHub claims. The 30-second admission lease is unchanged.
Expiration still fails closed, cancellation still returns immediately on an
acknowledged report, and no script execution is retried. A stateless Rust
regression test checks that the execution lease covers the complete 30-second
report deadline plus the normal 500 ms interval.

Follow-up verification: integration verification passed (11 API tests), all
30 preflight-policy tests passed, and all eight inert release/Play tests passed.
Cargo/rustc are absent in this workspace, so the new Rust test could not run here;
it is included in the existing `factoryd --lib stateless_` release/CI partition.
No gate scripts, CI coverage, release inputs, or historical rows were changed.
No live release or external effects were repeated.

## Follow-up: response-body transport failures

The shared client decoder previously mapped every successful-status JSON read
failure to `InvalidResponse`, including a timeout or disconnect while receiving
the body. Those failures bypassed the release reporter's transport retries even
when the server had already committed the receipt.

The decoder now reads the body with transport error handling before parsing
JSON. Interrupted bodies use the existing bounded, receipt-backed retry path;
fully received malformed JSON still fails immediately. Added a Runner regression
test for the latter permanent-error boundary. No release script is retried.

Verification: `.factory/validate.sh` passed (11 API tests); all 30 preflight-policy
tests and eight inert release/Play tests passed. Bash syntax checks passed for both
gate scripts and deployment/local-runner/SSH scripts. Cargo and rustc are absent,
so Rust tests could not run locally; the existing native release/CI partition
retains them. The 28-second integration watchdog, full release/platform/package
coverage, `.factory/release.json`, and historical runs are unchanged. No service,
live release, tag, upload, push, deployment, or restart was started.

## Follow-up: execution-level retry regression

The supplied failure is already addressed by the three preceding repairs in this
checkout. No additional product cause can be inferred from the Android lint tail.
Extended the existing inert Runner execution fixture to fail the first attempt
of every report, including checkout, live progress, and completion. It checks
stable receipts and full payloads across retries, successful completion, and one
script launch only. Existing literal-input and dirty-checkout assertions remain.

Verification: `.factory/validate.sh` passed (11 API tests), 30 preflight-policy
tests passed, and eight inert release/Play tests passed. Cargo/rustc are absent,
so the extended Rust fixture could not run here; the unchanged native release/CI
partition includes it. The integration watchdog, full source/native/Android
preflight and platform/package checks, release input contract, and original run
history remain intact. No release script was changed or executed, and no service
or external effect was started.
