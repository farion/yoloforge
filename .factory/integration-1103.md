# Factory integration 1103

- Base: `0d5b706c24a221065974194bbbd8950f47abcc18`
- Submission: `e51e35d8d469edda76e8d721ff6810ecfa22751d`
- Fast-forwarded the isolated checkout to the pinned base, then merged the
  submission without textual conflicts. Reviewed the Android and desktop
  transcript changes and their regression tests.

## Validation failure

The reported `C:/.../source/.factory/validate.sh: No such file or directory`
comes from passing a Windows-native absolute script argument to Bash, before
the validator starts. The pinned base already includes integration 1096's
repair: `validation_command` runs `bash -- .factory/validate.sh` with the
isolated source checkout as cwd, plus a Rust regression covering arguments,
cwd, exit status, stdout and stderr. This merge retains that repair unchanged.
No additional script or product repair is needed for the reported failure.

## Checks

- `bash .factory/validate.sh`: passed, including 11 API tests.
- `python3 scripts/test-preflight.py`: 26 tests passed.
- Bash syntax checks: validation, release, deployment and runner entrypoints.
- Inert relative-script fixtures in a directory containing spaces: success,
  exit 7, stdout/stderr and missing-script failure all behaved correctly.
- Inert release fixture rejected missing Factory context before side effects.
- `git diff --cached --check`: passed.

Cargo, rustc, rustfmt, Java and Node are not installed in this environment;
native and Android builds/tests remain in the existing release/CI gates.
Inspected CI, release orchestration and the shared preflight: full native,
Android, platform and packaging coverage remains unchanged before publishing.
The integration gate retains its 28-second process-tree watchdog within the
30-second budget, without cold compilation. `.factory/release.json` is unchanged.
No services, release, deployment, tags, uploads or pushes were started.
