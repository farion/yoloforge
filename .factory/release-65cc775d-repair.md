# Release 65cc775d-2575-4a24-9f31-f98cf2850ee6

Pinned base: `de0f300a048a43ead813368ea00267aec3f9c891`, already HEAD
and in this workspace's history before inspection.

Original attributes: `DEPLOY_PLAY_INTERNAL=true`, `DEPLOY_RS9TM=false`,
`DEPLOY_RUNNER_LOCAL=false`, `RESUME_TAG=""`.

Original output, preserved:

```text
Dieses Skript über Factory → Releases → Neues Release starten.

exit code: 1
```

The script exited at its first identity check: `FACTORY_RELEASE_ID`,
`FACTORY_RELEASE_RUNNER_ID`, or both were absent or empty in Bash. No signing,
preparation, gate, tag, build, or publication command was reached.

The base already includes commit `72bd1238`, which forwards the release
environment through WSLENV. That earlier repair is preserved, not repeated or
presented as a new fix. The supplied output contains neither the missing
variable names nor the executing runner's version or OS, so it cannot establish
why this invocation lost its identity.

This repair fixes the guard's misleading diagnostic: it now reports the exact
missing environment variable names and points Factory executions to the
runner-to-Bash environment handoff rather than only telling them to start a
Factory release again. It never prints identity values or secrets. The required
identity check still fails closed, before any setup. Offline fixtures cover
both new and resumed releases, each missing identity separately and together,
with both unset and empty variables. Existing valid-identity and setup-failure
fixtures continue to pass.

Verification:

- `python3 scripts/test-play-release.py`: 9 tests passed.
- `python3 scripts/test-preflight.py`: 36 tests passed.
- `bash .factory/validate.sh`: passed, including 11 API tests.
- `bash -n .factory/release.sh .factory/validate.sh scripts/deploy-local-main.sh`: passed.
- `git diff --check`: passed.

The Rust 2021 workspace, Android Gradle checks, native platform build matrix,
packaging coverage and full preflight release gate are unchanged. The
integration gate retains its 28-second process-tree watchdog within the
30-second total budget; no cold compilation is introduced. The release manifest
and its inputs are unchanged. Cargo/Rust are not installed in this maintenance
environment; no native build was attempted.

No release was rerun, and no services, uploads, deployments, tags or pushes were
started. Earlier run history is preserved. Restoring a failing runner's identity
handoff requires its actual launch environment; this diagnostic change does not
claim to have repaired or verified that unobserved runtime.
