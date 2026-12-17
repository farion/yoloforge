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
