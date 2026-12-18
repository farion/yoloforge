# Release c6fb89d7: verification at 2f45f362

The supplied historical tail reports Runner-to-Factory transport failure:
`ClientError::Transport` displays “Factory nicht erreichbar” in
`crates/factory-protocol/src/client.rs`. It contains no Android lint failure
diagnostic and does not identify the underlying connectivity failure.

The existing repair in `crates/factory-runner/src/releases.rs` is already
active: `execute` calls `report_reliably`, preserving the same receipt and
payload for up to three transient attempts within 30 seconds. Permanent and
invalid-response errors propagate without retries. Release execution is not
replayed. Inspected the existing offline fixtures for those cases; no new
product or tooling defect was established and no speculative change was made.

Reviewed shared Rust/Node/Android preflight, fresh/resume exact-commit release
authorization, and CI native platform builds and package verification before
publication. Scripts, checks, `.factory/release.json` and previous run history
remain unchanged. The cache-independent integration gate retains its
28-second process-group watchdog within the 30-second total budget.

`bash .factory/validate.sh` passed once, including all 11 API tests.
Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-43460f3e-integration-check.log`.
This is verification of the existing repair, not a new code fix. No services
started, release rerun, push, tag, upload or deployment occurred.

## Maintenance verification at e0950ad4

Source inspection again confirms that the supplied historical failure is
Runner-to-Factory transport loss, not an Android lint diagnostic. The current
reporting path already applies bounded retries to one unchanged receipt and
payload without replaying release execution. Offline fixtures cover recovery,
exhausted transient retries, permanent errors and invalid responses. The tail
does not identify the underlying outage or establish an additional safe repair.

Reviewed shared Rust/Node/Android preflight, fresh/resume exact-commit
authorization, and CI platform build, test, package and checksum prerequisites
before publication. No scripts, checks or release input contracts changed.
`bash .factory/validate.sh` passed once, including 11 API tests, under its
unchanged cache-independent 28-second process-group watchdog. Output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-e0950ad4-validation.log`.

This records verification, not a new technical fix. Prior run history remains
intact. No services started, release rerun, push, tag, upload or deployment occurred.
