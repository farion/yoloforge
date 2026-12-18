# Release c6fb89d7-6309-45a4-a255-bbf432525390: maintenance verification

## Inspection at `1756f8df`

The supplied historical failure is Runner-to-Factory `ClientError::Transport`
(`Factory nicht erreichbar`), not an Android lint diagnostic. Current
`crates/factory-runner/src/releases.rs:313-364` already retries reports with
one receipt and unchanged payload, at most three attempts within 30 seconds.
Permanent errors and invalid responses propagate; release execution is never
replayed. Inspected the existing offline recovery and exhaustion fixtures.
The supplied tail does not identify the underlying connectivity failure or
support another safe technical repair.

Reviewed Rust/Node/Android preflight, fresh/resume exact-commit authorization
and CI platform build, test, packaging and publication prerequisites.
Scripts, checks and `.factory/release.json` remain unchanged.
`bash .factory/validate.sh` passed once under its unchanged cache-independent
28-second process-group watchdog, including all 11 API tests.
Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-1756f8df-validation.log`.

This records verification of the existing repair, not a new technical fix.
Original run history remains intact. No services started, release rerun,
push, tag, upload or deployment occurred.

## Inspection at `37d8d6b4`

The supplied historical tail reports Runner-to-Factory `ClientError::Transport`
(`Factory nicht erreichbar`), not an Android lint diagnostic. Direct inspection
confirms that `crates/factory-runner/src/releases.rs:313-364` already retries
reporting with an unchanged receipt and payload, at most three attempts within
30 seconds. Release execution is not replayed; permanent errors and invalid
responses propagate. Existing offline fixtures cover recovery and exhaustion.
The tail does not identify the underlying connectivity failure or establish
another script or product defect supporting a safe repair.

Reviewed the Rust/Node/Android preflight, exact-commit fresh/resume release
authorization, and CI native platform build, test, packaging and publication
prerequisites. No scripts, checks or `.factory/release.json` inputs changed.
`bash .factory/validate.sh` passed once under its unchanged compilation-free
28-second process-group watchdog, including all 11 API tests. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-040bb485-validation.log`.

This records verification of the existing repair, not a new technical fix.
Original run history remains intact. No services started, release rerun, push,
tag, upload or deployment occurred.

## Inspection at `f1186feb`

The supplied historical tail reports Runner-to-Factory `ClientError::Transport`
(`crates/factory-protocol/src/client.rs:54`), not an Android lint failure.
Current release execution already uses `report_reliably` with an unchanged
receipt and payload, at most three attempts within 30 seconds. Inspected its
offline transient-recovery, exhaustion, permanent-error and invalid-response
fixtures. Release execution is not retried. The tail does not identify the
underlying connectivity failure or support an additional safe technical repair.

Reviewed Rust/Node/Android preflight, fresh/resume exact-commit authorization
and CI platform build, test, extracted-package and publication prerequisites.
Scripts, checks and `.factory/release.json` remain unchanged.

The compilation-free integration gate passed once under its unchanged
28-second process-group watchdog, including 11 API tests (3.688 seconds).
Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-integrator-43460f3e-gate.log`.

This records inspection of the existing repair, not a new product fix.
Original run history remains intact. No services started, release rerun,
push, tag, upload or deployment occurred.

## Inspection at `1171e3e0`

The supplied historical tail maps to Runner-to-Factory `ClientError::Transport`
(`Factory nicht erreichbar`), not an Android lint diagnostic. Current
`crates/factory-runner/src/releases.rs:313-364` already retries reporting with
one unchanged receipt and payload, at most three attempts within 30 seconds.
Permanent errors propagate; release execution is never replayed. Inspected
the offline recovery, retry-exhaustion and invalid-response fixtures. The tail
does not identify the underlying connectivity failure or establish another
technical defect supporting a safe code repair.

Reviewed Rust/Node/Android preflight, fresh/resume exact-commit authorization,
and CI platform build, test, extracted-package and checksum publication gates.
The unchanged compilation-free integration gate passed once, including all
11 API tests, under its 28-second process-group watchdog. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-1171e3e0-validation.log`.

This records verification of the existing repair, not a new technical fix.
Scripts, checks, `.factory/release.json` and previous run history remain unchanged.
No services started, release rerun, push, tag, upload or deployment occurred.

## Reinspection at `9c5990f7`

The supplied historical tail identifies Runner-to-Factory transport failure
(`ClientError::Transport`, displayed as `Factory nicht erreichbar`), not an
Android lint diagnostic. Direct inspection confirms the existing reporting
repair: one receipt and unchanged payload, at most three transient attempts
within 30 seconds, without replaying release execution. Permanent errors and
invalid responses propagate. Inspected the corresponding offline fixtures.
The tail does not identify the underlying outage or establish another defect
supporting a safe technical repair.

Reviewed Rust/Node/Android preflight, fresh/resume exact-commit authorization,
and CI native platform build, test, extracted-package and publication gates.
The unchanged compilation-free integration gate passed once under its 28-second
watchdog, including 11 API tests. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-9c5990f7-validation.log`.

This is a verification record, not a new code fix. Scripts, checks,
`.factory/release.json` and original run history remain unchanged. No services
started, release rerun, push, tag, upload or deployment occurred.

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

## Reinspection at `a5a0e504`

Direct source inspection confirms the same diagnosis and existing bounded
reporting repair in `crates/factory-runner/src/releases.rs:313-364`.
The historical tail does not identify the underlying connectivity failure or
support another safe code change. Reviewed the inert transient-recovery,
retry-exhaustion, permanent-error and invalid-response fixtures.

Reviewed the Rust/Node/Android preflight, exact-commit fresh/resume release
authorization, and CI native platform builds and extracted-package checks.
No scripts, checks or `.factory/release.json` inputs changed.
The unchanged integration gate passed once under its 28-second watchdog,
including all 11 API tests. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-current-maintenance-validation.log`.

This is a verification record, not a new technical repair. Prior history remains
intact. No services started, release rerun, push, tag, upload or deployment occurred.

## Reinspection at `0bd5008f`

The supplied historical tail still identifies Runner-to-Factory transport failure,
not an Android lint diagnostic. Direct inspection confirms that release execution
already uses `report_reliably` with a stable receipt and payload, at most three
transient attempts within 30 seconds. Permanent errors and invalid responses
propagate without retry; release execution is not replayed. Inspected the offline
fixtures for these cases. The tail does not identify the underlying connectivity
failure or support an additional safe script or product repair.

Reviewed the actual Rust/Node/Android preflight, fresh/resume exact-commit
authorization, CI platform matrix and extracted-package/checksum gates before
publication. Scripts, checks and `.factory/release.json` remain unchanged.

The unchanged integration gate passed once under its compilation-free 28-second
process-group watchdog, including all 11 API tests. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-current-integrator-gate.log`.

This records verification of the existing repair, not a new technical fix.
Original run history remains intact. No services started, release rerun, push,
tag, upload or deployment occurred.

## Reinspection at `b2387869`

The supplied historical failure maps to `ClientError::Transport` in
`crates/factory-protocol/src/client.rs:54`, not an Android lint diagnostic.
Direct inspection confirms that release reporting already retries an unchanged
receipt and payload at most three times within 30 seconds; permanent errors
propagate and release execution is never replayed. Inspected the existing offline
recovery, retry-exhaustion and invalid-response fixtures. The tail does not
identify the underlying outage or establish another defect supporting a safe
technical repair.

Reviewed Rust/Node/Android preflight, fresh/resume exact-commit authorization,
and CI native platform build, test, extracted-package and checksum publication
prerequisites. The unchanged compilation-free integration gate passed once,
including 11 API tests, under its 28-second process-group watchdog. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-b2387869-gate.log`.

This records verification of the existing repair, not a new code fix. Scripts,
checks, `.factory/release.json` and original run history remain unchanged.
No services started, release rerun, push, tag, upload or deployment occurred.

## Reinspection at `22662078`

The supplied historical tail identifies Runner-to-Factory transport failure
(`ClientError::Transport`), not an Android lint diagnostic. Direct inspection
confirms the existing repair in `crates/factory-runner/src/releases.rs:313-364`:
reporting retries the same receipt and payload at most three times within
30 seconds; permanent errors propagate and release execution is never replayed.
Inspected the offline recovery, exhaustion and invalid-response fixtures. The
tail does not identify the underlying outage or support another safe code repair.

Reviewed Rust/Node/Android preflight, fresh/resume exact-commit authorization,
and CI native platform build, test, extracted-package and publication gates.
The unchanged compilation-free integration gate passed once in 8 seconds,
including all 11 API tests, under its 28-second process-group watchdog. Output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-maintenance-current-validation.log`.

This is verification of the existing repair, not a new technical fix. Scripts,
checks, `.factory/release.json` and previous run history remain unchanged.
No services started, release rerun, push, tag, upload or deployment occurred.
