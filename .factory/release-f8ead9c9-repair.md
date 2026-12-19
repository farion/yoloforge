# Release f8ead9c9-a8ff-4f76-aaa5-de997bac3ba6: release environment forwarding

Base: `64e4819b9fd08795eba345188c85b1afd3fd16b9` (already HEAD at start).
Original attributes: `DEPLOY_PLAY_INTERNAL=true`, `DEPLOY_RS9TM=false`,
`DEPLOY_RUNNER_LOCAL=false`, `RESUME_TAG=""`.
Original output:

```text
Dieses Skript über Factory → Releases → Neues Release starten.

exit code: 1
```

This is the first identity guard in `.factory/release.sh`: at least one of
`FACTORY_RELEASE_ID` and `FACTORY_RELEASE_RUNNER_ID` was empty in Bash.
No signing setup, gate, preparation, tag or publishing command was reached.
The output does not identify which variable was missing or the runner OS.

The runner sets both variables on the native child process, but its supported
Windows `bash.exe`/WSL launch path did not list them in `WSLENV`. WSL does not
import arbitrary Windows environment variables without that bridge. This is a
concrete launch defect that produces the guard failure even for a Factory job.
The repair forwards the freshly configured IDs, attributes and inputs by name
through `WSLENV` on Windows. Values remain in the child environment, never argv
or the temporary script. Only the project-cache variable receives path
translation. Stale conversion flags for overridden variables are replaced;
entries for removed credentials and shell-injection variables are removed.
Unrelated WSL environment entries and native Unix behavior are preserved.

The identity guard remains mandatory. Offline shell fixtures verify that
missing IDs still stop both new and resumed releases before any setup. Rust
regressions cover forwarding, stale flags, removed variables, empty resume tags,
secret-safe arguments, and Bash success/failure with the forwarded identity and
an input containing spaces and punctuation.

Verification:

- `python3 scripts/test-play-release.py`: 9 tests passed (inert fixtures only).
- `python3 scripts/test-preflight.py`: 30 tests passed.
- `bash .factory/validate.sh`: passed, including 11 API tests.
- `bash -n .factory/release.sh .factory/validate.sh scripts/deploy-local-main.sh`: passed.
- `git diff --check`: passed.
- Rust/Cargo are absent here; the added Rust tests were not executed. They
  remain part of the existing native preflight and Windows CI test coverage.

The release manifest/input contract, 28-second integration watchdog, full
native/Android preflight, platform build matrix and packaging checks are
unchanged. No checks were weakened or skipped by this repair. No release was
retried; no services, builds, downloads, uploads, deployments, tags or pushes
were started. Existing release history was not modified.
