## Inspection at `6172de4c`

The supplied historical error is Runner-to-Factory `ClientError::Transport`
(`Factory nicht erreichbar`), not an Android lint diagnostic. Direct source
inspection confirms that `execute` already uses `report_reliably` with one
receipt and unchanged payload, at most three transient attempts within
30 seconds. Permanent errors propagate; release execution is never replayed.
Existing offline fixtures cover recovery, retry exhaustion and invalid responses.
The tail does not identify the underlying outage or establish another defect
supporting a safe code repair.

Reviewed Rust/Node/Android preflight, fresh/resume exact-commit authorization,
and CI platform build, test, extracted-package and checksum publication gates.
The unchanged, compilation-free integration gate passed once, including
11 API tests, under its 28-second process-group watchdog. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-6172de4c-validation.log`.

This records verification of the existing repair, not a new technical fix.
Scripts, checks, `.factory/release.json` and previous run history remain unchanged.
No services started, release rerun, push, tag, upload or deployment occurred.

## Inspection at `19cf875d`

The supplied historical failure is Runner-to-Factory `ClientError::Transport`
(`Factory nicht erreichbar`), not an Android lint diagnostic. Current
`execute` already uses `report_reliably` with one receipt and unchanged payload,
at most three transient attempts within 30 seconds. Permanent errors propagate;
release execution is never replayed. Inspected the offline recovery, exhaustion
and invalid-response fixtures. The tail does not identify the underlying outage
or establish an additional defect supporting a safe code repair.

Reviewed Rust/Node/Android preflight, fresh/resume exact-commit authorization,
and CI native platform builds, tests, extracted-package checks and complete-release
checksum prerequisites before publication. The unchanged, compilation-free
integration gate passed once, including 11 API tests, under its 28-second
process-group watchdog. Output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-19cf875d-validation.log`.

This records verification of the existing repair, not a new technical fix.
Scripts, checks, `.factory/release.json` and previous run history remain unchanged.
No services started, release rerun, push, tag, upload or deployment occurred.

## Inspection at `fb2749a0`

The supplied historical failure maps to `ClientError::Transport` (“Factory
nicht erreichbar”), not an Android lint diagnostic. Current release execution
already uses `report_reliably` with one receipt and unchanged payload, at most
three transient attempts within 30 seconds. Permanent errors propagate; release
execution is never replayed. Inspected the existing inert recovery, exhaustion
and invalid-response fixtures. The tail does not identify the underlying outage
or establish an additional technical defect supporting a safe code repair.

Reviewed Rust/Node/Android preflight, fresh/resume exact-commit authorization,
and CI native platform build, test, packaging and publication prerequisites.
`bash .factory/validate.sh` passed once, including 11 API tests, under its unchanged
cache-independent 28-second process-group watchdog. Output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-fb2749a0-gate.log`.

This records verification of the existing repair, not a new technical fix.
Scripts, checks, `.factory/release.json` and original run history remain unchanged.
No services started, release rerun, push, tag, upload or deployment occurred.

## Inspection at `520d96bf`

The supplied historical failure is Runner-to-Factory `ClientError::Transport`
(`Factory nicht erreichbar`), not an Android lint diagnostic. Current
`crates/factory-runner/src/releases.rs` already retries reporting with the same
receipt and payload at most three times within 30 seconds; permanent errors
propagate and release execution is never replayed. Inspected the existing inert
recovery, retry-exhaustion and invalid-response fixtures. The tail does not
identify the underlying outage or establish an additional safe code repair.

Reviewed Rust 2021/Node/Android preflight, fresh/resume exact-commit release
authorization, and CI native platform builds, tests, extracted-package checks
and complete-release checksum prerequisites before publication.
`bash .factory/validate.sh` passed once, including 11 API tests, under its
unchanged cache-independent 28-second process-group watchdog. Output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-520d96bf-gate.log`.

This records verification of the existing repair, not a new technical fix.
Scripts, checks, `.factory/release.json` and original run history remain unchanged.
No services started, release rerun, push, tag, upload or deployment occurred.

## Inspection at `5b2bfbf8`

The supplied historical failure is Runner-to-Factory `ClientError::Transport`
(`Factory nicht erreichbar`), not an Android lint diagnostic. Source inspection
confirms that `execute` already uses `report_reliably` with one receipt and
unchanged payload, at most three transient attempts within 30 seconds. Permanent
errors propagate; release execution is never replayed. The tail does not identify
the underlying outage or establish an additional script or product defect.

Reviewed Rust/Node/Android preflight, fresh/resume exact-commit authorization,
and CI platform build, test, packaging and checksum publication prerequisites.
`bash .factory/validate.sh` passed once, including 11 API tests, under its
unchanged compilation-free 28-second watchdog. Log:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-5b2bfbf8-validation.log`.

This records verification of the existing repair, not a new technical fix.
Scripts, checks, `.factory/release.json` and original run history remain unchanged.
No services started, release rerun, push, tag, upload or deployment occurred.

## Inspection at `c81e05e7`

The supplied historical tail reports Runner-to-Factory `ClientError::Transport`
(`Factory nicht erreichbar`), not an Android lint diagnostic. Direct inspection
confirms that `execute` already uses `report_reliably`: one receipt and payload,
at most three transient attempts within 30 seconds, without replaying release
execution. `update_release` bounds individual progress requests to eight seconds.
The tail does not identify the underlying outage or establish another defect
supporting a safe product or script repair.

Reviewed the Rust 2021/Node/Android preflight, fresh/resume exact-commit
authorization, and CI native platform build, test and package publication
dependencies. The unchanged compilation-free integration gate passed once,
including 11 API tests, under its 28-second watchdog. Output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-c81e05e7-gate.log`.

This is a diagnosis record, not a new technical fix. Scripts, checks,
`.factory/release.json` and previous run history remain unchanged. No services
started, release rerun, push, tag, upload or deployment occurred.

## Inspection at `47a170d8`

The supplied historical tail maps to `ClientError::Transport` in
`crates/factory-protocol/src/client.rs`, not an Android lint diagnostic.
Current release reporting already retries an unchanged payload and receipt
at most three times within 30 seconds; permanent errors propagate and release
execution is never replayed. Inspected the existing offline retry fixtures.
The tail does not identify the underlying outage or establish another defect
that supports a safe technical repair.

Reviewed the Rust/Node/Android preflight, fresh/resume exact-commit release
authorization, and CI native build, test, packaging and checksum prerequisites
before publication. The unchanged, compilation-free integration gate passed
once, including 11 API tests, under its 28-second watchdog. Output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-47a170d8-integration.log`.

This records inspection, not a new technical fix. Scripts, checks,
`.factory/release.json` and prior run history remain unchanged. No services
started, release rerun, push, tag, upload or deployment occurred.

## Inspection at `d09debe4`

The supplied historical failure maps to `ClientError::Transport` in
`crates/factory-protocol/src/client.rs:54`, not an Android lint diagnostic.
Current `report_reliably` already retries one receipt and unchanged payload
at most three times within 30 seconds; permanent errors propagate and release
execution is never replayed. Inspected the existing offline recovery,
retry-exhaustion and invalid-response fixtures. The tail does not identify
the underlying outage or establish another defect supporting a safe repair.

Reviewed Rust/Node/Android preflight, fresh/resume exact-commit authorization,
and CI platform/package/checksum publication prerequisites. The unchanged,
compilation-free integration gate passed once, including 11 API tests, under
its 28-second watchdog. Output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-d09debe4-validation.log`.

This is verification of the existing repair, not a new technical fix.
Scripts, checks, `.factory/release.json` and original run history remain
unchanged. No services started, release rerun, push, tag, upload or deployment
occurred.

## Inspection at `24afb43a`

The supplied historical tail maps to Runner-to-Factory `ClientError::Transport`
(`Factory nicht erreichbar`), not an Android lint diagnostic. Current reporting
already retries one receipt and unchanged payload up to three times within
30 seconds; permanent errors propagate and release execution is never replayed.
Server receipt writes remain transactional with a 45-second lease. The output
does not identify the underlying outage or establish an additional safe repair.

Reviewed Rust/Node/Android preflight, fresh/resume exact-commit authorization,
and CI native platform build, test, packaging and checksum publication gates.
`bash .factory/validate.sh` passed once, including 11 API tests, under its unchanged
cache-independent 28-second watchdog. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-43460f3e-maintenance-check.log`.

This records verification of the existing repair, not a new technical fix.
Scripts, checks, `.factory/release.json` and original run history remain unchanged.
No services started, release rerun, push, tag, upload or deployment occurred.

## Inspection at `edb517af`

The supplied historical tail identifies Runner-to-Factory transport failure:
`ClientError::Transport` renders “Factory nicht erreichbar”. It does not show
an Android lint diagnostic or completion. Current `report_reliably` already
retains one receipt and payload across at most three transient attempts within
30 seconds; permanent errors propagate and release execution is never replayed.
Server receipt and log writes are transactional, with a 45-second lease.
The tail does not establish an additional defect supporting a safe code repair.

Reviewed Rust/Node/Android preflight, fresh/resume exact-commit authorization,
and CI native platform build, test, package and checksum publication prerequisites.
`bash .factory/validate.sh` passed once, including 11 API tests, under its
unchanged cache-independent 28-second watchdog. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-edb517af-gate.log`.

This is an inspection record, not a new technical fix. Scripts, checks,
`.factory/release.json` and original run history remain unchanged. No services
started, release rerun, push, tag, upload or deployment occurred.

## Verification at `d403854b`

The supplied historical tail reports Runner-to-Factory transport loss, not an
Android lint diagnostic. `crates/factory-runner/src/releases.rs` already retries
reports with an unchanged receipt and payload, at most three attempts within
30 seconds. Permanent errors propagate; release execution is never replayed.
Existing inert tests cover transient recovery, exhausted retries and invalid
responses. The tail does not identify the underlying network outage or support
an additional code repair.

Reviewed the Rust 2021/Node/Android preflight, exact-commit fresh/resume release
authorization, and CI platform builds, package tests and checksum prerequisites
before publication. `bash .factory/validate.sh` passed once, including 11 API
tests. Log:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-current-maintenance-gate.log`.
The cache-independent 28-second watchdog, release scripts, checks and
`.factory/release.json` input contract remain unchanged.

This is verification of the existing repair, not a new technical fix. Prior run
history is preserved. No services started, release rerun, push, tag, upload or
deployment occurred.

## Verification at `82daa8f8`

The supplied historical tail identifies `ClientError::Transport` (“Factory
nicht erreichbar”), not a Gradle lint failure. Current runner reporting already
retains one receipt and payload across three transient attempts within 30 seconds,
without retrying permanent failures or replaying release execution. Server receipt
writes are transactional with a 45-second lease. The output establishes no
additional technical defect; no speculative script or product repair was made.

Reviewed the Rust/Node/Android preflight, exact-commit fresh/resume release gate,
and Linux/macOS/Windows build, test and package prerequisites before publication.
`bash .factory/validate.sh` passed once, including 11 API tests, under its unchanged
28-second process-group watchdog. Output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-82daa8f8-validation.log`.

This is a verification record, not a new repair. Scripts, checks, release input
contract and prior run history remain unchanged. No services started, release
rerun, push, tag, upload or deployment occurred.

## Inspection at `02576c35`

The supplied historical tail identifies `ClientError::Transport` (“Factory
nicht erreichbar”), not an Android lint diagnostic. Source inspection confirms
the existing repair retries reporting with one receipt and unchanged payload,
at most three attempts within 30 seconds; permanent errors propagate and release
execution is not replayed. The tail establishes no additional defect to repair.

Reviewed the Rust/Node/Android preflight, exact-commit fresh/resume release gate,
and CI native platform/package publication prerequisites. The compilation-free
integration worker retains its 28-second watchdog. `bash .factory/validate.sh`
passed once, including 11 API tests; output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-current-validation.log`.

This records verification of the existing repair, not a new technical fix.
Scripts, checks, release inputs and original run history remain unchanged.
No services, release rerun, push, tag, upload or deployment occurred.

## Inspection at `a6055a32`

The supplied tail maps to `ClientError::Transport`, not an Android lint
diagnostic. Direct inspection confirms the existing reporting repair: one
receipt and payload, up to three transient attempts within 30 seconds, no
permanent-error retry and no replay of release execution. The historical
output does not establish an additional defect; no speculative repair was made.

Reviewed Rust/Node/Android preflight, fresh/resume exact-commit authorization,
and CI platform build/package prerequisites before publication. The integration
gate passed once, including 11 API tests, under its unchanged 28-second
watchdog. Log:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-integrator-gate.log`.

This is a verification-only record. Scripts, checks, release inputs and original
run history remain unchanged. No services started, release rerun, push, tag,
upload or deployment occurred.

# Release c6fb89d7: maintenance inspection

Input: `factory_project_merge=43460f3e0de964e0730faece423258c0cf2d3a3d`.

The retained tail ends with `Release failed: Factory nicht erreichbar`.
`crates/factory-protocol/src/client.rs:54` maps that message to
`ClientError::Transport`; it is not a Gradle lint diagnostic. The tail does not
identify the underlying network outage or show Android lint completion.

The current execution path in `crates/factory-runner/src/releases.rs:313-363`
already retries transient reporting failures with one receipt and payload,
at most three attempts within 30 seconds. It never retries release execution.
This historical output establishes no additional defect requiring a code repair.

Inspected the Rust 2021/Node/Android preflight, the 28-second integration
watchdog, fresh and resumed exact-commit release authorization, and CI
platform/package publication dependencies. No scripts, checks or release input
contracts were changed. Existing run history remains intact.

This is a diagnosis-only commit, not a new technical fix. No tests were repeated,
services started, release rerun, push, tag, upload or deployment performed.

## Reinspection at `fdd3d394`

The same retained failure still identifies report transport, not a failing
Gradle check. Direct source inspection confirms the existing bounded retry
in `crates/factory-runner/src/releases.rs:343-364`, stable report receipts,
and transactional deduplication in `crates/factoryd/src/store/releases.rs`.
The existing offline fixtures cover transient recovery, exhausted retries,
permanent errors and single script execution. The tail does not identify the
network outage's cause; another technical change would be speculative.

Verified that the integration worker remains cache-independent under its
28-second watchdog, and that fresh/resumed releases require exact-commit
gate evidence. Full Rust/Node/Android checks, native builds, platform
packaging and checksum verification remain in the release/CI paths before
publication. No script, check, release input or historical record was changed.
No tests or release execution were repeated, no services started, and no
external effects performed. This update records inspection only.

## Verification at `2a16be6f`

The supplied historical failure still maps to `ClientError::Transport`, not
an Android lint diagnostic. Inspected the existing reporting repair and its
offline fixtures: stable receipt/payload, three transient attempts within
30 seconds, no permanent-error retry, and no replay of release execution.
Server report deduplication remains transactional with a 45-second lease.
The tail provides no additional script or product defect to repair safely.

Reviewed fresh/resumed exact-commit release authorization, full
Rust/Node/Android preflight and CI platform/package publication prerequisites.
Ran `bash .factory/validate.sh` once: passed in 8 seconds, without compilation
or services. Full output: `/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-integration.log`.
The 28-second integration watchdog, release scripts, checks, release input
contract and original run history remain unchanged. This is a verification
record, not a new technical fix. No release rerun or external effects occurred.

## Maintenance verification at `7f3d9282`

The supplied tail still identifies a reporting transport failure, not a Gradle
lint error. Current runner code retries the same report receipt/payload up to
three times within 30 seconds; server receipt deduplication is transactional.
Existing offline fixtures cover transient recovery, exhausted retries, permanent
errors and single execution of the committed release script. No additional
technical defect is established by this historical output.

Inspected the Rust/Node/Android gates and native CI platform/package matrix:
fresh preparation requires the full exact-commit gate before tagging, resume
requires matching evidence, and publication depends on successful builds and
package verification. The integration gate remains compilation-free with its
28-second process-group watchdog; the release input contract is unchanged.

Ran `bash .factory/validate.sh` once successfully. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-maintenance-43460f3e.log`.
This is an inspection record, not a new repair. No checks were weakened, scripts
changed, services started, release rerun, or external effects repeated. Existing
run history is preserved.

## Inspection at `7004e62e`

The retained failure maps to `ClientError::Transport`, not an Android lint
diagnostic. Direct inspection confirms that release reporting already retries
one receipt and unchanged payload up to three times within 30 seconds; permanent
errors propagate and script execution is not retried. The server lease remains
45 seconds. The supplied tail establishes no additional defect to repair.

Reviewed the cache-independent 28-second integration watchdog, full
Rust/Node/Android preflight, fresh/resume exact-commit release authorization,
and CI platform/package publication prerequisites. Scripts, checks, release
inputs and original run history remain unchanged. No tests were repeated or
new results claimed; no services, release rerun, push, tag, upload or deployment
ran. This commit records inspection only.

## Verification at `b1af24ce`

The retained tail reports Factory transport loss, not an Android lint failure.
The existing runner repair still retries only reporting: one receipt and payload,
at most three attempts within 30 seconds; permanent errors propagate without
retry. No additional technical defect is established by this historical output,
so no speculative product or script changes were made.

Inspected the Rust/Node/Android preflight, fresh/resume exact-commit release
authorization, and Linux/macOS/Windows native build, test and package gates.
Publication still depends on platform builds and complete checksum verification.
The integration worker remains compilation-free under its 28-second watchdog.
`bash .factory/validate.sh` passed once in 9 seconds; output is retained at
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-b1af24ce-validation.log`.

This is a verification record, not a new repair. Release inputs, checks, scripts
and prior history are unchanged. No services started, release rerun, push, tag,
upload or deployment occurred.

## Verification at `d1326365`

The supplied historical error is `ClientError::Transport` (“Factory nicht
erreichbar”), not a Gradle lint diagnostic. Inspected the existing reporting
repair: one receipt and unchanged payload, three transient attempts within
30 seconds, no permanent-error retry and no release execution replay. Server
receipt writes remain transactional with a 45-second lease. The supplied tail
does not identify the network outage's cause or establish another defect.

Reviewed the Rust/Node/Android preflight, exact-commit fresh/resume release
authorization and CI platform/package publication prerequisites. The integration
gate remains cache-independent under its 28-second process-group watchdog.
`bash .factory/validate.sh` passed once, including 11 API tests. Output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-d1326365-validation.log`.

No speculative code repair was made. Scripts, checks, release inputs and
original run history remain unchanged. No services started, release rerun,
push, tag, upload or deployment occurred.
## Inspection at `e36c1006`

The retained failure is `ClientError::Transport` (“Factory nicht erreichbar”),
not an Android lint diagnostic. Direct inspection confirms the existing repair
in `crates/factory-runner/src/releases.rs`: reporting retains one receipt and
payload across at most three transient attempts within 30 seconds; permanent
errors propagate and release execution is never replayed. Server report writes
remain transactional with a 45-second lease. The supplied historical tail does
not establish another defect, so no speculative code change was made.

Reviewed the Rust/Node/Android preflight, exact-commit fresh/resume release gate
and native CI build/package publication dependencies. The cache-independent
integration watchdog remains 28 seconds. `bash .factory/validate.sh` passed
once; output: `/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-e36c1006-validation.log`.

This is an inspection-only record. Scripts, checks, release inputs and original
run history are unchanged. No services started, release rerun, push, tag,
upload or deployment occurred.
## Inspection at `d50c473e`

The retained tail maps to `ClientError::Transport`, not an Android lint
diagnostic. Direct inspection confirms that release reporting already retains
one receipt and payload across three transient attempts within 30 seconds,
without retrying permanent failures or replaying release execution. Server
receipt writes remain transactional with a 45-second lease. The supplied output
does not establish an additional technical defect; no speculative repair was made.

Reviewed the Rust/Node/Android preflight, exact-commit fresh/resume release gate
and native CI build/package publication prerequisites. `bash .factory/validate.sh`
passed once, including 11 API tests; output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-integrator-validation.log`.
The cache-independent 28-second watchdog, release scripts, checks, release input
contract and original run history remain unchanged. No services started, release
rerun, push, tag, upload or deployment occurred. This records verification only.

## Inspection at `6e0ef88e`

The retained tail reports Runner-to-Factory transport loss, not an Android lint
diagnostic. Direct inspection confirms the existing `report_reliably` repair:
one receipt and payload, at most three transient attempts within 30 seconds,
permanent errors propagated, and no release execution replay. Server receipt
writes are transactional and the lease is 45 seconds. The supplied output
does not establish another technical defect warranting a safe code change.

Reviewed Rust/Node/Android preflight, exact-commit fresh/resume authorization,
and CI platform/package prerequisites before publication. Ran
`bash .factory/validate.sh` once successfully; output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-6e0ef88e-validation.log`.
The compilation-free 28-second watchdog, release scripts, checks, input contract
and original run history remain unchanged. This records verification only.
No services, release rerun, push, tag, upload or deployment occurred.
## Inspection at `c0c84305`

The retained failure is `ClientError::Transport` (“Factory nicht erreichbar”),
not an Android lint diagnostic. Current `execute` already uses
`report_reliably`: one receipt and payload, up to three transient attempts
within 30 seconds, no permanent-error retry and no replay of release execution.
Server report writes remain transactional with a 45-second lease. The supplied
tail establishes no additional technical defect warranting a code change.

Reviewed Rust/Node/Android preflight, fresh/resume exact-commit authorization,
and CI platform build/package publication dependencies. The integration gate
passed once under its unchanged cache-independent 28-second watchdog; log:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-c0c84305-validation.log`.
Scripts, checks, release input contract and original run history remain intact.
This is a verification record, not a new repair. No services started, release
rerun, push, tag, upload or deployment occurred.
## Verification at `9398cf43`

The retained failure maps directly to `ClientError::Transport` in
`crates/factory-protocol/src/client.rs:54`, not an Android lint diagnostic.
Current release reporting already retries an unchanged receipt and payload
up to three times within 30 seconds; permanent errors propagate and release
execution is not replayed. Inspected the existing offline retry fixtures.
The supplied tail does not establish another technical defect or identify
the network outage's underlying cause; no speculative repair was made.

Reviewed the Rust/Node/Android preflight, fresh/resume exact-commit release
authorization and CI platform/package checks before publication. Scripts,
checks, release inputs and prior history remain unchanged. The compilation-free
integration gate retains its 28-second process-group watchdog.

`bash .factory/validate.sh` passed once, including 11 API tests. Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-9398cf43-validation.log`.
This is verification of the existing repair, not a new code fix. No services,
release rerun, push, tag, upload or deployment occurred.

## Verification at `710a7a9f`

The supplied tail ends in `ClientError::Transport`, rendered as
“Factory nicht erreichbar” by `crates/factory-protocol/src/client.rs:54`.
It contains no Android lint failure. The underlying network outage cannot
be identified from this tail.

Inspected the existing repair in `crates/factory-runner/src/releases.rs`:
`execute` uses `report_reliably`, preserving one receipt and payload across
at most three transient attempts within 30 seconds. Permanent failures
propagate; release execution is never retried. Existing offline fixtures
cover transient recovery, exhausted attempts and permanent errors. Server
receipt/log writes are transactional, with a 45-second execution lease.
No additional defect justifying a speculative code change was found.

Reviewed shared Rust/Node/Android preflight, exact-commit fresh/resume release
authorization, and CI platform builds and package verification before
publication. Scripts, checks, `.factory/release.json` and prior run history
remain unchanged. The cache-independent integration gate retains its
28-second process-group watchdog within the 30-second budget.

`bash .factory/validate.sh` passed once, including all 11 API tests.
Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-current-validation.log`.
This records verification of the existing repair only. No services started,
release rerun, push, tag, upload or deployment occurred.
## Maintenance verification at `18005b1e`

The supplied failure is `ClientError::Transport`, displayed as “Factory nicht
erreichbar” (`crates/factory-protocol/src/client.rs:54`), not an Android lint
diagnostic. The tail does not identify the underlying connectivity failure.
The existing repair in `crates/factory-runner/src/releases.rs` already retries
one report receipt and payload at most three times within 30 seconds, without
replaying release execution. Offline fixtures cover transient recovery,
exhausted attempts, permanent errors and invalid responses. No additional
technical defect was established; no speculative script or product edit made.

Reviewed shared Rust/Node/Android preflight, fresh/resume exact-commit release
authorization, and CI platform/package checks before publication. Scripts,
checks, `.factory/release.json` and previous run history remain unchanged.
The integration gate retains its cache-independent 28-second process-group
watchdog within the 30-second budget.

`bash .factory/validate.sh` passed once, including 11 API tests.
Full output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-43460f3e-maintenance-validation.log`.
No services started, release rerun, push, tag, upload or deployment occurred.
## Inspection at `db0fe835`

The supplied historical tail reports Runner-to-Factory transport failure
(`ClientError::Transport`), not an Android lint diagnostic. The current runner
already retries the same report receipt and payload up to three times within
30 seconds, without replaying release execution. Offline fixtures cover transient,
permanent and invalid-response failures. No additional defect is established
by this output; no speculative product or script change was made.

Reviewed the Rust/Node/Android preflight, fresh/resume exact-commit release
authorization, and native CI build/package prerequisites before publication.
`bash .factory/validate.sh` passed once, including 11 API tests, with the
unchanged 28-second watchdog and no compilation or test services. Output:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-current-gate.log`.

This is an inspection record, not a new technical repair. Checks, scripts,
`.factory/release.json` and prior run history remain unchanged. No release
rerun, push, tag, upload or deployment occurred.
## Maintenance verification at `cfd4680b`

The supplied historical tail ends with a Runner-to-Factory transport failure
(`ClientError::Transport`), not an Android lint diagnostic. Current
`crates/factory-runner/src/releases.rs` already routes reports through
`report_reliably`: the same receipt and payload are retried at most three times
within 30 seconds; permanent errors propagate and release execution is not
replayed. The tail does not identify the underlying connectivity failure.
No additional defect was established, so no speculative tooling change was made.

Reviewed shared Rust/Node/Android preflight, fresh/resume exact-commit gate
authorization, and CI platform builds and packaging before publication.
Scripts, checks, `.factory/release.json` and previous run history remain intact.
The integration gate retains its compilation-free 28-second process-group
watchdog within the total 30-second budget.

`bash .factory/validate.sh` passed once, including all 11 API tests.
Log: `/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-cfd4680b-validation.log`.
No services, release rerun, push, tag, upload or deployment occurred.

## Maintenance verification at `c93dc9ac`

The supplied historical failure is `ClientError::Transport`, displayed as
“Factory nicht erreichbar”, not an Android lint diagnostic. Inspected the
existing reporting repair and offline fixtures in
`crates/factory-runner/src/releases.rs`: one receipt and unchanged payload,
at most three transient attempts within 30 seconds, permanent errors propagated,
and no replay of release execution. The tail does not identify the underlying
connectivity failure or establish a further defect; no speculative repair made.

Reviewed shared Rust/Node/Android preflight, fresh/resume exact-commit
authorization, and CI native platform builds, package tests and complete
release checksum verification before publication. Scripts, checks, release
inputs and previous history remain unchanged.

`bash .factory/validate.sh` passed once, including 11 API tests, under its
unchanged cache-independent 28-second process-group watchdog.
Log: `/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-c93dc9ac-gate.log`.
This records verification only. No services started, release rerun, push,
tag, upload or deployment occurred.

## Maintenance verification at `2cd4ed07`

The supplied historical failure maps to Runner-to-Factory
`ClientError::Transport` (“Factory nicht erreichbar”), not Android lint.
Inspected the existing reporting repair and offline fixtures: one receipt,
unchanged payload, at most three transient attempts within 30 seconds,
permanent errors propagated, and no replay of release execution. The tail
does not identify the underlying connectivity failure or establish another
defect supporting a safe code change.

Reviewed shared Rust/Node/Android preflight, fresh/resume exact-commit
authorization, and CI native platform builds, extracted-package tests and
complete-release checksum verification before publication. Scripts, checks,
`.factory/release.json` and previous history remain unchanged.

`bash .factory/validate.sh` passed once, including 11 API tests, under its
unchanged compilation-free 28-second process-group watchdog. Log:
`/data/factory.sqlite3.opencode/tmp/opencode/c6fb89d7-2cd4ed07-gate.log`.
This records verification of the existing repair, not a new technical fix.
No services started, release rerun, push, tag, upload or deployment occurred.
