# Release c6fb89d7: inspection at 87f46cf5

The supplied historical tail reports Runner-to-Factory transport failure:
`crates/factory-protocol/src/client.rs:54` maps `ClientError::Transport`
to “Factory nicht erreichbar”. It contains no Android lint diagnostic and
does not identify the underlying connectivity failure.

The existing repair in `crates/factory-runner/src/releases.rs:313-364`
already retries report delivery with one receipt and unchanged payload,
at most three attempts within 30 seconds. Permanent errors propagate;
release execution is never replayed. Inspected the offline recovery,
retry-exhaustion and invalid-response fixtures. No additional code repair
is supported by the supplied failure.

Reviewed the Rust 2021/Node/Android preflight, fresh/resume exact-commit
release authorization, and CI platform builds, tests, extracted-package
checks and checksum prerequisites before publication. The unchanged,
compilation-free integration gate passed once, including 11 API tests,
under its cache-independent 28-second process-group watchdog. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-87f46cf5-validation.log`.

This records verification of the existing repair, not a new technical fix.
Scripts, checks, `.factory/release.json` and prior run history remain
unchanged. No services started, release rerun, push, tag, upload or
deployment occurred.
