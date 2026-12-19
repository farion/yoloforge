# Release a1dcddd2-d5b7-4d37-b9db-8f6f8d2fd92f

Base: `e3faea5096a6dd3488d961655623bc428b79e7ef` (workspace HEAD before repair).

## Failure and repair

Bash exited 127 opening the runner-generated script at
`C:/Users/reinh/AppData/Local/yoloforge/YoloForge/data/runners/b8cdd67b-0611-4e3d-a577-3929e83f24d3/.runner-tmp-7ib0G0/factory-release-ARL4oB.sh`.
The runner used `git_path` to normalize a native Windows path, but that does
not translate it into a Bash/WSL filesystem path. The release script never
started.

The runner now creates its exclusive, automatically removed temporary script
beside the checkout and invokes Bash with a relative `../factory-release-*.sh`
argument. The working directory remains the verified checkout; no temporary
file dirties that checkout. Environment filtering, null stdin, output reporting,
cancellation, exit status propagation and release history remain unchanged.

Cross-platform Rust fixtures cover relative arguments, checkout paths with
spaces/quotes, working directory, clean checkout, stdout/stderr, success,
nonzero exit, cleanup and missing-script failure without fallback execution.
Existing full release and native platform gates still include runner tests;
the bounded integration gate and `.factory/release.json` contract are unchanged.

## Verification

- `bash .factory/validate.sh`: passed, including 11 API tests, without Cargo or
  build caches; the existing 28-second process-tree watchdog remains intact.
- `python3 scripts/test-play-release.py`: 8 offline tests passed.
- Inert Bash launcher fixtures: success, exit 7 and missing-script exit 127
  passed; also checked working directory, output, clean checkout and cleanup.
- `bash -n .factory/validate.sh .factory/release.sh`: passed.
- `git diff --check`: passed.
- Cargo and rustc are not installed in this workspace, so the added Rust tests
  must execute in the existing Linux/macOS/Windows native CI gates.

No release was rerun, no service was started, and no push, tag, upload or
deployment was performed. The failed run and its attributes are preserved.
