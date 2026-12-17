# Factory integration 1112: CRLF checkout repair

- Immutable base: `204f22886cefbef8ddf4fec0abf3a12915dc56a1`.
- Submitted merge: `0f7bd70e6895ea16190c5f784e1d05dfffde4b40`.
- The starting checkout is the submitted merge and already contains the base
  and earlier validation-launch repairs. No textual conflicts remain.
- Preserve the submitted Android/desktop integration journal changes, API
  contract, translations and runner consent changes unchanged.

## Diagnosis and repair

Reproduced the exact `set: pipefail\r: invalid option name` failure by executing
a CRLF copy of the validation script. Both committed entrypoints contain LF,
but their checkout attributes previously allowed `core.autocrlf=true` to
convert them to CRLF on Windows.

Require `*.sh text eol=lf` in `.gitattributes`, covering validation, release and
their shell helpers. A regression uses an isolated Git index/checkout with
`core.autocrlf=true`; an unprotected control file proves CRLF conversion is
active, while both real entrypoints and a nested shell fixture retain LF.
It also syntax-checks those scripts and verifies the release entrypoint rejects
missing Factory context before any external effect.

## Verification

- Exact CRLF failure reproduced in an inert temporary file.
- `PYTHONDONTWRITEBYTECODE=1 python3 scripts/test-preflight.py`: 27 tests passed,
  including checkout conversion, watchdog exit propagation, both integration
  branches and release-proof failure handling.
- `bash .factory/validate.sh`: passed, including 11 API tests.
- `bash -n`: validation, release, deployment, local-runner and SSH entrypoints.
- `git diff --check`: passed.

The integration gate retains its 28-second process-tree watchdog and no cold
compilation within the 30-second budget. Full native/Android builds, offline
tests, platform matrix and package checks remain in the release/CI gates before
publication. `.factory/release.json` is unchanged. Cargo, rustc, rustfmt, Java
and Node are not installed here; their full checks were not run locally.
No services, release, deployment, tags, uploads or pushes were started.
