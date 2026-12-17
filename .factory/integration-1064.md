# Factory 1064 integration verification

Pinned base: `a62c3a93dd95abbdd04a98369033b0e905926c1c`

Submitted candidate: `17fe0808f31008d6bd4fc8c5d2992a9f4f40f2a4`

The reported validation error was:

> Validation execution error: Git operation failed; inspect repository/worktree before retrying

The isolated checkout started clean at the submitted candidate. The pinned base
is already its first parent; earlier integration and script-repair commits are
reachable through its second parent. There are no unmerged index entries.
Both pinned commits resolve, and `git fsck --connectivity-only --no-reflogs`
for these commits succeeds (only dangling-object notices).

The supplied error contains no failed Git command or underlying stderr. Git
operations and the integration gate succeed in this checkout, so no product or
script defect can be attributed to that error. Preserve the existing repairs
rather than speculate or weaken validation. The final integration commit uses
the exact pinned base and submitted candidate as its two parents.

Checks:

- `git diff --check a62c3a93dd95abbdd04a98369033b0e905926c1c HEAD`: passed.
- `bash .factory/validate.sh`: passed, including 11 API tests, generated-source
  verification, syntax checks, Factory JSON and workspace lock versions.
- `PYTHONDONTWRITEBYTECODE=1 python3 scripts/test-preflight.py`: 26 tests passed,
  including watchdog exit propagation, disk-exhaustion failure handling and
  full-release-proof failure handling.

The integration watchdog remains bounded to 28 seconds inside the 30-second
budget and does not compile cold dependencies. Rust/native, Android and
packaging coverage remain in the existing preflight and release workflows.
No services, release, deployment, tags or pushes were started. The release
scripts and `.factory/release.json` input contract are unchanged.
