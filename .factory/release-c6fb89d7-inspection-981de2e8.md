# Release c6fb89d7: inspection at `981de2e8`

The supplied historical tail identifies Runner-to-Factory transport loss:
`ClientError::Transport` renders “Factory nicht erreichbar” in
`crates/factory-protocol/src/client.rs`. It does not show an Android lint
diagnostic or successful lint completion.

The current repair in `crates/factory-runner/src/releases.rs` already retries
reporting with one receipt and unchanged payload, at most three attempts within
30 seconds. Permanent errors propagate; release execution is never replayed.
Inspected the inert recovery, exhaustion and invalid-response tests. The supplied
tail does not identify the underlying outage or establish another safe code fix.

Reviewed the Rust 2021/Node/Android preflight, exact-commit fresh/resume release
authorization, and CI platform build, test and extracted-package prerequisites
before publication. The release input contract and all checks remain unchanged.

`bash .factory/validate.sh` passed once, including 11 API tests, under its
unchanged compilation-free 28-second process-group watchdog. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-981de2e8-validation.log`.

This is verification of the existing repair, not a new technical fix. Prior run
history is preserved. No services started, release rerun, push, tag, upload or
deployment occurred.
