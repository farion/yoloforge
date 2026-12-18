# Release c6fb89d7: inspection at `7e84bc7b`

The supplied historical failure is Runner-to-Factory `ClientError::Transport`
(`Factory nicht erreichbar`), not an Android lint diagnostic. The current
`crates/factory-runner/src/releases.rs` already retries report delivery with
one receipt and unchanged payload, at most three attempts within 30 seconds.
Permanent failures propagate; release execution is never retried. Inspected
the existing offline recovery, exhaustion and invalid-response fixtures.
The supplied tail establishes no additional defect supporting a safe repair.

Reviewed the Rust/Node/Android preflight, fresh/resume exact-commit release
authorization, and CI platform build, test, packaging and checksum prerequisites.
The unchanged, compilation-free integration gate passed once in 9 seconds,
including 11 API tests, under its 28-second process-group watchdog. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-7e84bc7b-validation.log`.

This records verification of the existing repair, not a new technical fix.
Scripts, checks, `.factory/release.json` and original run history remain unchanged.
No services started, release rerun, push, tag, upload or deployment occurred.
