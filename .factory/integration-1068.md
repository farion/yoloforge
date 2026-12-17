# Factory 1068 integration verification

Pinned base: `17e46f9072f4ebbeda50ca6701806cf224651132`

Submitted candidate: `7bb23ce0035540e1bf6d2c35afb1afb8714223bc`

The reported execution failure was `No space left on device (os error 28)`.
It does not identify a failing command or filesystem. On this retry the checkout
filesystem has 9.7 GB available and more than 6.4 million free inodes.
Object connectivity, index writes and the integration gate succeed; the storage
failure does not reproduce. No caches, unrelated worktrees or user files were
removed, and no system configuration was changed.

The initial clean checkout fast-forwarded to the pinned base, preserving existing
script-repair commits. The submitted candidate then merged without conflicts.
Its GUI change keeps draft queueing alive while MCP grants load and processes
the response through the same submission helper as the task editor. Its
regression test checks the waiting state and subsequent automatic submission.
No additional product or script change is justified by the supplied storage
error. This merge records both exact pinned commits as parents.

Checks on the merged source:

- `bash .factory/validate.sh`: passed inside the existing 28-second watchdog,
  including 11 API tests (5.986 seconds), generated API/intent-state checks,
  Python/TOML syntax, Factory JSON and workspace lock versions.
- `PYTHONDONTWRITEBYTECODE=1 python3 scripts/test-preflight.py`: 26 tests passed
  in 0.278 seconds, including ENOSPC fail-closed behavior, watchdog exit
  propagation and full-release-proof failure handling.
- `bash -n .factory/validate.sh .factory/release.sh scripts/deploy-local-main.sh
  scripts/release-runner-local.sh`: passed.
- `git diff --cached --check`, `git fsck --connectivity-only --no-dangling`
  and `git write-tree`: passed; no unmerged index entries.
- Optional Rust parsing could not run: `rustfmt: command not found`. Neither
  Cargo nor rustc is available on this runner, so native GUI tests were not run.

The integration gate remains cache-independent, with no cold compilation and
a total 30-second budget. Full native builds/tests, Android checks and extracted
package tests remain in the existing preflight and platform workflows. Release
publication depends on native and Android artifacts and checks completeness
and checksums before publishing; the local release path requires full
preflight/build proof. No check was weakened, removed or bypassed.
Release scripts and the `.factory/release.json` input contract are unchanged.
No services, user GUIs, releases, deployments, tags, uploads or pushes were run.

## Retry of exact candidate `6e4dced55e8f0f72208d83a141543bf8465441aa`

Factory again reported only `Validation execution error: No space left on
device (os error 28)`, without command output. The isolated checkout already
contained that candidate and its pinned base, including all existing script
repairs; there were no pending changes or conflicts. No further merge content
resolution or speculative product/script change is necessary.

On this retry the checkout filesystem has 9.7 GB available and more than
6.4 million free inodes. `git fsck --connectivity-only --no-dangling` and
`git write-tree` succeed. The exact candidate's integration gate passes,
including all 11 API tests (5.395 seconds); all 26 preflight regression tests
pass (0.187 seconds). These tests cover ENOSPC failure reporting, watchdog
failure propagation and release-proof rejection. Shell syntax checks for both
Factory gates and both deployment helpers pass. Cargo and rustfmt are not
installed, so native GUI compilation/tests cannot run on this worker.

Inspection confirms the integration gate still uses its existing 28-second
process-group watchdog without cold compilation, within the 30-second budget.
Full native/platform tests, Android checks and extracted-package verification
remain in the release paths before publication/deployment. The release scripts
and `.factory/release.json` input contract remain unchanged. No check was
weakened or skipped to obtain a passing integration result.

The only new tracked change is this retry record. The resulting merge records
the exact pinned base and submitted candidate as its two parents, retaining
the existing GUI fix and script repairs. No unrelated storage was removed and
no service, release, deployment, tag, upload or push was run.

## Retry of exact candidate `9fe59879a8f24bd39cf00a16a37aaf4ba3d3e413`

The reported `Validation execution error: No space left on device (os error
28)` again contains no failing command or filesystem. This isolated checkout
already contains the exact candidate and pinned base, including the existing
script repairs. The index and worktree were clean and no merge conflicts exist.
The checkout filesystem currently has 9.7 GB and over 6.4 million inodes free.
Git object connectivity and index/tree writes succeed. The supplied storage
failure does not reproduce, so no speculative product or script repair is made.

Verification on this retry:

- `bash .factory/validate.sh`: passed, including all 11 API tests (5.024
  seconds), generated-source checks and integration contracts.
- `PYTHONDONTWRITEBYTECODE=1 python3 scripts/test-preflight.py`: all 26 tests
  passed (0.314 seconds), including storage errors, watchdog failures and
  release-proof rejection.
- `bash -n .factory/validate.sh .factory/release.sh
  scripts/deploy-local-main.sh scripts/release-runner-local.sh`: passed.
- `git fsck --connectivity-only --no-dangling`, `git write-tree` and
  `git diff --check`: passed; no unmerged index entries.
- Cargo, rustc and rustfmt are absent on this worker; native GUI compilation
  and tests could not run here.

The reviewed GUI change and its regression test are retained unchanged.
The integration gate retains its cache-independent checks and 28-second
process-group watchdog within the 30-second budget. Inspection of the actual
CI workflows and release scripts confirms native/platform builds and tests,
Android checks, packaging and checksum verification remain before publication
or deployment. Both Factory scripts and the release input contract are
unchanged. No checks were weakened, removed or bypassed.

This retry record is the only tracked change. The resulting merge uses the
exact pinned base and submitted candidate as its two parents. No unrelated
files or caches were removed, no branch was switched, and no services,
releases, deployments, tags, uploads or pushes were run.

## Retry of exact candidate `b3fe4057121630f322fcd9c1b057af5f46ebbcda`

The candidate and immutable base were already present in the clean isolated
checkout, with no unmerged entries. Existing script repairs and the GUI MCP
queue fix are retained. The supplied error is a validation execution failure,
not output from a failing project check; it identifies no exhausted filesystem.
The checkout and temporary directories currently share a filesystem with
9.7 GB and 6,420,129 inodes free. Object connectivity and index/tree writes pass.
The reported ENOSPC error does not reproduce, so no speculative script or
product change, storage cleanup, or system configuration change is made.

Checks on this candidate:

- `bash .factory/validate.sh`: passed, including 11 API tests (5.974 seconds),
  generated-source checks and integration contracts.
- `PYTHONDONTWRITEBYTECODE=1 python3 scripts/test-preflight.py`: 26 tests passed
  (0.403 seconds), including ENOSPC fail-closed behavior, watchdog errors and
  full-release-proof failure handling.
- Shell syntax checks passed for both Factory gates and deployment helpers.
- `git fsck --connectivity-only --no-dangling`, `git write-tree` and
  `git diff --check` passed.

The integration gate retains its 28-second process-group watchdog, no cold
compilation and a total 30-second budget. Native/platform builds and tests,
Android checks and package verification remain in the release gates before
publication/deployment. Release scripts and `.factory/release.json` are
unchanged. Cargo, rustc and rustfmt are absent, so native GUI tests cannot run
on this worker. No checks were weakened, removed or bypassed.

This verification record is the only new tracked change. The merge records
the exact immutable base and submitted candidate as parents. No services,
releases, deployments, tags, uploads, pushes or branch switches were performed.

## Retry of exact candidate `df99965f925c15335c8a000933df4423129e33ad`

The supplied execution error is ENOSPC while creating
`/home/frre/.local/share/yoloforge/runners/1832c095-eb6c-4699-a3a3-88de0741f48a/.runner-tmp-kVRrM1/factory-validation-aENG6H`.
This is runner temporary-directory creation, before the project gate starts;
changing a project check cannot repair that allocation failure. That runner
directory is absent on this worker. The current checkout and temporary
filesystem have 9.7 GB and over 6.4 million inodes free. No unrelated files
were deleted or system configuration changed.

The submitted commit already includes the immutable base, prior script repairs,
and the MCP queue fix. No conflict resolution or additional product/script
repair is necessary. Verification on this worker:

- `bash .factory/validate.sh`: passed, including 11 API tests (3.534 seconds),
  generated-source checks and integration contracts.
- `PYTHONDONTWRITEBYTECODE=1 python3 scripts/test-preflight.py`: 26 tests passed
  (0.254 seconds), including fail-closed ENOSPC, watchdog failure propagation
  and rejection of unsuccessful full-release proofs.
- Shell syntax checks passed for both Factory gates and deployment helpers.
- `git fsck --connectivity-only --no-dangling` and `git diff --check` passed.

The 28-second process-group watchdog and 30-second integration budget remain
unchanged, with no cold compilation. Full native, Android, platform and package
checks remain in the release/CI gates before publication or deployment.
`.factory/release.json` is unchanged. Rust tooling is unavailable on this
worker, so native GUI tests were not run here. No services or live releases
were started, and no check was weakened, removed or bypassed.

This diagnostic record is the only new tracked change. The resulting merge
records the exact immutable base and submitted candidate as its two parents.

## Retry of exact candidate `1db2ac3929f8bd04c149397f3d9724441bedc4d3`

The clean checkout already contains the immutable base and submitted candidate,
including the existing script repairs; neither merge nor conflict resolution
is needed. The supplied ENOSPC execution error identifies no failing command
or filesystem. The checkout and temporary filesystem currently have 9.7 GB
and over 6.4 million inodes free. Git connectivity and index/tree writes pass.
The execution error does not reproduce, so no speculative product/script
change or unrelated storage cleanup is justified.

Verification:

- `bash .factory/validate.sh`: passed, including 11 API tests (3.798 seconds),
  generated-source checks and integration contracts.
- `PYTHONDONTWRITEBYTECODE=1 python3 scripts/test-preflight.py`: 26 tests
  passed (0.306 seconds), covering ENOSPC fail-closed behavior, watchdog errors
  and release-proof rejection.
- Shell syntax checks for both Factory gates and deployment helpers,
  `git fsck --connectivity-only --no-dangling`, `git write-tree` and
  `git diff --check`: passed.

The integration gate retains its 28-second process-group watchdog within the
30-second total budget and performs no cold compilation. Full native/platform,
Android and package checks remain in the release paths before publication or
deployment. Neither gate nor `.factory/release.json` is changed. Cargo, rustc
and rustfmt are absent on this worker, so native GUI compilation/tests cannot
run here. No check was weakened, removed or bypassed.

This record is the only new tracked change. The resulting commit records the
exact immutable base and submitted candidate as parents. No services,
releases, deployments, tags, uploads, pushes or branch switches were performed.
