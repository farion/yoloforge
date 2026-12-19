# Release 278822cc-0e57-4ef8-85de-b543ff97a6ff: snapshot clone timeout

Factory base: `e53be23f4c14ad67940c796fd63b9423b257611d` (already HEAD
before diagnosis; clean workspace).

The reported `Git clone timed out after 5s` originates in
`crates/factory-runner/src/releases.rs::snapshot_job`, before the committed
release script executes. It used the ordinary Git helper for a complete local
clone with `--no-hardlinks`, a pinned-object fetch, and full checkout. In
production that helper assigns these operations the five-second probe budget.
Test builds instead allow 30 seconds, masking the production limit.

Route these three operations through the existing `git_bulk` helper: each has
a finite 15-minute budget and retains the existing child/helper termination,
exit-status checks, and error propagation. Ref/configuration probes keep their
short budget. Pinned-commit/configuration validation, remote removal and
per-execution checkout isolation are unchanged. Existing failed execution
directories and run history are never removed or overwritten.

The offline Rust snapshot fixture now records all three bulk operations and
injects a fetch failure after cloning. It asserts immediate failure, no checkout
or release-script materialization, retention of the failed Git directory, and
rejection of a retry that would overwrite it.

Verification:

- `.factory/validate.sh` passed, including 11 API tests; its 28-second watchdog
  and total 30-second integration budget are unchanged.
- Source preflight passed 77 Python/tooling tests and API generation. Its final
  Java verification failed with `FileNotFoundError: 'javac'`; this environment
  has no JDK. Full log:
  `/data/factory.sqlite3.opencode/tmp/opencode/release-278822cc-source.log`.
- The focused Rust snapshot test could not start: `cargo` is absent
  (`No such file or directory (os error 2)`). The regression remains included
  in the existing native release/CI runner-test gate.
- `git diff --check` passed.

No scripts or release inputs changed. Full native/Android/platform/test/package
release gates remain intact, before publication/deployment. No services,
release retries, tags, pushes, uploads, deployments, or other external release
effects were started.
