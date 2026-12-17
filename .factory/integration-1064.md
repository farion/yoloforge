# Factory 1064 integration verification

Pinned base: `a62c3a93dd95abbdd04a98369033b0e905926c1c`

Submitted candidate: `c93c0917a9853ee16a8d0c993c0fc1e90bec5c28`

The reported validation error was:

> Validation execution error: No space left on device

The isolated checkout started clean at the submitted candidate. The pinned base
is already its first parent; earlier integration and script-repair commits are
reachable through its second parent. There are no unmerged index entries.
Both pinned commits resolve. Existing script-repair commits remain reachable
through the submitted candidate; no merge conflict requires a content change.

The supplied error identifies exhausted runner storage, but contains no failed
command or allocation path. At retry, `df -h .` reports 9.7 GB available on the
113 GB filesystem (92% used); `df -i .` reports 6,420,409 free inodes (15% used).
The failure does not reproduce in this checkout. The integration gate performs
no cold compilation, and the existing ENOSPC handling fails closed without
retrying or waiving checks. Preserve those repairs; no script or product change
is justified by this infrastructure error. No unrelated caches or workspaces
were deleted. The final integration commit uses the exact pinned base and
submitted candidate as its two parents.

Checks:

- `git diff --check a62c3a93dd95abbdd04a98369033b0e905926c1c HEAD`: passed.
- `bash .factory/validate.sh`: passed, including 11 API tests, generated-source
  verification, syntax checks, Factory JSON and workspace lock versions.
- `PYTHONDONTWRITEBYTECODE=1 python3 scripts/test-preflight.py`: 26 tests passed,
  including watchdog exit propagation, disk-exhaustion failure handling and
  full-release-proof failure handling.
- `bash -n .factory/validate.sh .factory/release.sh scripts/deploy-local-main.sh
  scripts/release-runner-local.sh`: passed. Release scripts were parsed only;
  no release commands were executed.

The integration watchdog remains bounded to 28 seconds inside the 30-second
budget and does not compile cold dependencies. Rust/native, Android and
packaging coverage remain in the existing preflight and release workflows.
No services, release, deployment, tags or pushes were started. The release
scripts and `.factory/release.json` input contract are unchanged.
CI still covers Linux x86_64/aarch64, macOS aarch64 and Windows x86_64 builds,
native tests and extracted packages. Release publication depends on native
packages and signed Android artifacts, then verifies completeness/checksums
before publication. The local release path requires full preflight proof before
tagging and external publication/deployment.
