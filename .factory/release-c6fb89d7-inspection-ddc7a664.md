# Release c6fb89d7: inspection at ddc7a664

The supplied historical tail ends with Runner-to-Factory transport failure:
`ClientError::Transport` renders “Factory nicht erreichbar” in
`crates/factory-protocol/src/client.rs:54`. It contains no Android lint
diagnostic or completion and does not identify the underlying outage.

The existing repair in `crates/factory-runner/src/releases.rs:343-364`
retries reporting with the same receipt and payload, at most three attempts
within 30 seconds. Permanent errors propagate; release execution is not
replayed. Inspected the offline recovery, retry-exhaustion and invalid-response
fixtures. This output supports no additional safe technical repair.

Reviewed Rust/Node/Android preflight, fresh/resume exact-commit authorization,
and CI platform build, test, package and checksum publication prerequisites.
The unchanged integration gate passed once under its cache-independent
28-second watchdog, including 11 API tests:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-ddc7a664-validation.log`.

This is an inspection record, not a new code fix. Scripts, checks, release
inputs and original run history remain unchanged. No services started,
release rerun, push, tag, upload or deployment occurred.
