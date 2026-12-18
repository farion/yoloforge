# Release c6fb89d7: inspection at dcfe321f

The supplied historical failure is Runner-to-Factory transport loss:
`crates/factory-protocol/src/client.rs:54` maps `ClientError::Transport`
to “Factory nicht erreichbar”. The tail contains no Android lint error.
It does not identify the underlying network outage.

The existing repair in `crates/factory-runner/src/releases.rs:343-364`
already retries reporting with one receipt and unchanged payload, at most
three attempts within 30 seconds. Permanent errors propagate; release
execution is never replayed. Inspected offline recovery, retry-exhaustion,
and invalid-response fixtures. No additional code repair is supported by
the supplied failure.

Reviewed Rust/Node/Android preflight, exact-commit fresh/resume release
authorization, and CI platform build, test, packaging and checksum
publication prerequisites. The unchanged compilation-free integration gate
passed once, including 11 API tests, under its 28-second watchdog:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-dcfe321f-gate.log`.

This records verification of the existing repair, not a new technical fix.
Scripts, checks, `.factory/release.json` and prior run history are unchanged.
No services started, release rerun, push, tag, upload or deployment occurred.
