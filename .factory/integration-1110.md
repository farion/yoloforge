# Factory integration 1110

- Base: `7e0a3c9519df3c743410f3776d451bcd374ffc05`
- Submission: `da47e3e553a88b490e07923252fb7e41ed85a422`
- Fast-forwarded to the immutable base, then merged the submission without
  textual conflicts. Retained the existing script-launch repair from the base.
- Reviewed the submitted reviewer-session change: each review retains its
  ticket, source, prompt and profile but clears continuation so an expired
  native session cannot prevent a new review. Its stateless regression covers
  both successful prior reviews and failed legacy continuations.

## Reported validation failure

The Windows-native absolute `C:/.../source/.factory/validate.sh` argument fails
in Bash before the script executes. The existing `validation_command` repair
in `crates/factory-runner/src/project_checks.rs` launches
`bash -- .factory/validate.sh` with the checkout as cwd, avoiding shell-specific
absolute-path conversion. Its Rust regression checks arguments, cwd, exit
status and both output streams. Neither pinned parent removes this repair;
no additional script or product change is needed for this reported error.

## Checks and retained gates

- `bash .factory/validate.sh`: passed, including 11 API tests.
- `python3 scripts/test-preflight.py`: 26 tests passed, including watchdog
  failure propagation, integration failure handling and release-proof checks.
- `bash -n`: validation, release, deployment, local-runner and SSH entrypoints.
- Inert Bash fixtures in a directory with spaces: success, exit 7,
  stdout/stderr and missing-script failure passed.
- Inert release fixture rejected missing Factory context before side effects.
- `git diff --cached --check`: passed.

Inspected the shared preflight, release gate and CI workflows. The integration
gate retains its 28-second process-tree watchdog within the 30-second budget
and does not compile against cold caches. Full native builds/tests, platform,
Android and packaging checks remain in the release/CI gates before publication.
The release input contract `.factory/release.json` is unchanged.

Cargo, rustc, rustfmt, Java and Node are not installed here; their checks remain
in the existing release/CI gates. No services, live release, deployment, tags,
uploads or pushes were started.
