# Factory integration 1096

- Base: `0cfdd704ae5779e5bb4a2ac09f52b95dacae7b94`
- Submission: `65966914e9e278c3920fdc2e01c74ea9cf392f50`
- Fast-forwarded to the immutable base, retaining its earlier script repairs;
  the submitted changes then merged without textual conflicts.

## Repairs

The runner passed a native `C:/.../source/.factory/validate.sh` argument to
Bash, which could not open it. Launch the tracked relative script from the
already selected checkout directory instead. A service-free Rust regression
test asserts the relative arguments/cwd and preserves exit status and both
output streams. Regenerated the API inventory for the submitted DELETE route,
which otherwise failed the integration documentation check.

## Checks

- `.factory/validate.sh`: passed, including 11 API tests.
- `python3 scripts/test-preflight.py`: 26 tests passed.
- Bash syntax checks for validation and release scripts; Git whitespace checks.
- Inert relative-script fixtures: success, exit 7, stdout/stderr, missing script.
- Release entrypoint rejects missing Factory context before side effects.
- Cargo, rustc and rustfmt are not installed in this worktree environment;
  the new Rust test and native builds must run in Factory/CI.

The 28-second watchdog within the 30-second integration budget, release input
contract, full preflight, platform builds and packaging gates are unchanged.
No services, release, upload, tag, deployment or push were started.
