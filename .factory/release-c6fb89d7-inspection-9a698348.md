# Release c6fb89d7: inspection at `9a698348`

The supplied historical tail ends with Runner-to-Factory transport failure:
`ClientError::Transport` renders “Factory nicht erreichbar” in
`crates/factory-protocol/src/client.rs`. It contains neither an Android lint
diagnostic nor lint completion, and does not identify the underlying outage.

The current repair in `crates/factory-runner/src/releases.rs` already retries
report delivery with one receipt and unchanged payload, at most three attempts
within 30 seconds. Permanent errors propagate; release execution is never
replayed. Inspected the existing offline transient recovery, exhausted retry
and invalid-response fixtures. No additional technical defect supporting a
safe code change was established from this failure.

Reviewed Rust 2021/Node/Android preflight, fresh/resume exact-commit release
authorization, and CI native platform builds, tests, extracted-package checks
and publication prerequisites. The unchanged compilation-free integration gate
passed once under its 28-second process-group watchdog, including 11 API tests.
Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-9a698348-validation.log`.

This records verification of the existing repair, not a new code fix. Scripts,
checks, `.factory/release.json` and original run history remain unchanged.
No services started, release rerun, push, tag, upload or deployment occurred.
