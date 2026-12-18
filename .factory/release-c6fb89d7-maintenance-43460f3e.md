# Release c6fb89d7-6309-45a4-a255-bbf432525390: maintenance verification

The supplied historical tail ends with Runner-to-Factory transport failure:
`ClientError::Transport` renders `Factory nicht erreichbar` in
`crates/factory-protocol/src/client.rs:54`. It contains no Android lint
diagnostic and does not identify the underlying connectivity failure.

The current `crates/factory-runner/src/releases.rs:313-364` already routes
release updates through `report_reliably`: at most three transient attempts
within 30 seconds, retaining the same receipt and payload. Execution is not
replayed. Inspected its offline recovery, exhaustion, permanent-error and
invalid-response fixtures. No additional technical repair is supported by
this historical output.

Reviewed the Rust 2021/Node/Android preflight and CI platform build/package
coverage. Fresh preparation checks the exact release commit before tagging;
resume requires proof for the exact tagged commit. These gates remain intact.
No scripts or `.factory/release.json` inputs changed.

`bash .factory/validate.sh` passed once, including all 11 API tests, under its
unchanged compilation-free 28-second process-group watchdog. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-43460f3e-maintenance-gate.log`.

This records verification of the existing repair, not a new product fix.
Original run history was preserved. No services started, release rerun,
push, tag, upload, deployment or other release effects occurred.
