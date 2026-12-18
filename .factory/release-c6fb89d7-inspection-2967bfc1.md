# Release c6fb89d7: inspection at `2967bfc1`

Maintenance input: `factory_project_merge=43460f3e0de964e0730faece423258c0cf2d3a3d`.

The supplied historical tail ends with Runner-to-Factory reporting transport
failure: `ClientError::Transport` renders “Factory nicht erreichbar” in
`crates/factory-protocol/src/client.rs`. It does not show an Android lint
diagnostic or successful lint completion.

The existing repair in `crates/factory-runner/src/releases.rs` already retries
one report receipt and unchanged payload up to three times within 30 seconds.
Permanent errors propagate; release execution is never retried. Server receipt
and log writes are transactional, with a 45-second execution lease. Reviewed
offline fixtures for transient recovery, exhausted retries, permanent errors,
invalid responses and single script execution. This tail does not identify the
network outage's underlying cause or establish another defect to repair.

Inspected the Rust 2021/Node/Android preflight, fresh/resume exact-commit
authorization and native CI platform/package publication prerequisites.
`bash .factory/validate.sh` passed once, including 11 API tests, under its
unchanged cache-independent 28-second process-group watchdog. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-maintenance-verification-final.log`.

This is verification of the existing repair, not a new code fix. Scripts,
checks, `.factory/release.json` and prior run history remain unchanged.
No services started, release rerun, push, tag, upload or deployment occurred.
