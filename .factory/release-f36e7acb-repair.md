# Release f36e7acb-fc79-4d28-a0f3-7505739b4bb1 repair

Base: `a46eeb32676f1c627949fe91e727f0f3c8bc60ba` (already HEAD before repair).

The native preflight failed three `session_permissions` integration tests.
`set_session_permissions` had acquired a read-before-write shortcut: it added
an unexpected GET and could return success without submitting an explicit
update whose PATCH would be rejected. Another test requires unchanged
permissions to remain read-only during routine reconciliation.

Separate the contracts instead of dropping either check:

- Explicit `set_session_permissions` always PATCHes and verifies the exact
  persisted session identity and permissions after acknowledgement.
- `ensure_session_permissions` first reads and skips the write only for an
  exact match. Engineer session reconciliation uses this operation.
- Keep all four original integration tests unchanged in their assertions;
  preserve the read-only regression with the reconciliation operation and add
  coverage for successful, ignored, rejected, missing and wrong-session
  reconciliation.

Verification:

- `bash .factory/validate.sh`: passed, including 20 read-boundary tests and
  11 API tests, generated-source checks and syntax/contracts checks.
- `python3 scripts/test-preflight.py`: 39 passed. Full output:
  `/data/factory.sqlite3.opencode/tmp/opencode/release-f36e7acb-preflight-tests.log`.
- `git diff --check`: passed.
- `cargo test --locked -p factory-opencode --test session_permissions`:
  could not start because Cargo is absent; Rustc is also absent. Rust tests
  therefore remain unexecuted in this repair environment.

The 28-second integration watchdog, full release preflight/build coverage,
platform/package CI, release scripts and `.factory/release.json` are unchanged.
No release, tag, upload, deployment or test service was started. Existing run
history is untouched.
