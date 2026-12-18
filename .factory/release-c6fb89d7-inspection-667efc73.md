# Release c6fb89d7-6309-45a4-a255-bbf432525390

The supplied historical tail ends with Runner-to-Factory transport failure:
`ClientError::Transport` displays `Factory nicht erreichbar` in
`crates/factory-protocol/src/client.rs`. It does not show an Android lint
diagnostic or identify the underlying connectivity failure.

Direct source inspection confirms the existing repair in
`crates/factory-runner/src/releases.rs`: `execute` uses `report_reliably`,
retaining one receipt and payload for at most three transient attempts within
30 seconds. Permanent errors propagate; release execution is never replayed.
Inspected the offline recovery, exhaustion and invalid-response fixtures.
No additional safe technical repair is supported by this historical output.

Reviewed the Rust 2021/Node/Android preflight, fresh/resume exact-commit
authorization, and CI native platform builds, tests, extracted-package checks
and complete-release checksum prerequisites before publication. Scripts,
checks and `.factory/release.json` inputs remain unchanged.

The compilation-free integration gate passed once under its unchanged
28-second process-group watchdog, including all 11 API tests. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-667efc73-validation.log`.

This records verification of the existing repair, not a new product fix.
Original run history remains intact. No services started, release rerun,
push, tag, upload or deployment occurred.
