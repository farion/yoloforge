# Release c6fb89d7: inspection at `ce919e92`

The supplied historical tail ends with Runner-to-Factory transport failure:
`ClientError::Transport` renders “Factory nicht erreichbar”. It shows neither
an Android lint diagnostic nor lint completion. The underlying outage is not
identified by this output.

The current repair in `crates/factory-runner/src/releases.rs` already retries
report delivery with the same receipt and payload, at most three attempts
within 30 seconds. Permanent errors propagate; release execution is never
replayed. Inspected the offline recovery, exhaustion and invalid-response
fixtures. No additional defect supporting a safe code change was established.

Reviewed the Rust 2021/Node/Android preflight, fresh/resume exact-commit
authorization and CI platform build/test/package publication prerequisites.
The unchanged, compilation-free integration gate passed once, including all
11 API tests, under its 28-second process-group watchdog. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-ce919e92-validation.log`.

This records verification of the existing repair, not a new technical fix.
Scripts, checks, `.factory/release.json` and original run history remain
unchanged. No services started, release rerun, push, tag, upload or deployment
occurred.
