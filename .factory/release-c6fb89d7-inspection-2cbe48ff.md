# Release c6fb89d7: verification at 2cbe48ff

The retained tail reports `ClientError::Transport` (“Factory nicht erreichbar”),
not an Android lint diagnostic. It does not identify the underlying connectivity
failure. In the current `crates/factory-runner/src/releases.rs`,
`report_reliably` already retries transient transport/server errors with one
receipt and unchanged payload, at most three attempts within 30 seconds.
Permanent errors propagate; release execution is never retried by this helper.
No additional defect was established, so no speculative code change was made.

Reviewed the Rust/Node/Android preflight and release entry points. Fresh releases
require the exact-commit full gate before tagging; resumed releases require its
matching proof before builds/uploads/deployment. CI retains native platform
builds, packaging and complete artifact/checksum verification before publication.
The release manifest, scripts, checks and historical records remain unchanged.

`bash .factory/validate.sh` passed once, including all 11 API tests, with its
unchanged cache-independent 28-second process-group watchdog inside the
30-second total budget. Full log:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-2cbe48ff-validation.log`.

No services were started. No release rerun, push, tag, upload or deployment was
performed. This commit records verification, not a new technical repair.
