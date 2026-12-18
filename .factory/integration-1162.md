# Factory integration 1162

- Factory base: `5146ff6461038c9d419643309e05319b3f171c2a`.
- Submitted release: `9f1e4ec653a7ad82ed49096da3842942ba60d5be`.
- Retained the worktree's existing release transport and gate repairs, merged
  the Factory base first, then merged the submitted release.
- Resolved the two independent schema-138 migrations with schema 139:
  add the receipt column only if absent and reinstall the merger blocker
  constraint. This handles either previously installed schema-138 variant
  as well as upgrades from schema 137. Added a stateless wiring regression.
- The release bumped Cargo workspace/lock versions but omitted generated API
  versions. Ran `python3 docs/api/generate.py`; the only resulting changes
  are the three OpenAPI version fields from `0.2.94` to `0.2.95`.

Checks:

- `bash .factory/validate.sh`: passed, including 11 API tests, syntax/contracts,
  workspace lock versions and generated intent states, under the unchanged
  28-second watchdog (30-second total integration budget).
- `python3 scripts/test-preflight.py`: 30 tests passed.
- `bash -n .factory/validate.sh .factory/release.sh`: passed.
- `git diff --check`: passed.
- `python3 scripts/preflight.py`: the separate nine-second quick-check watchdog
  expired during API tests, both concurrently and alone. Its limit and checks
  remain unchanged. `rustfmt` is not installed in this environment, and no
  Cargo target cache is present; no cold native build was started.
- Inspected the actual Rust 2021/Android stack, native CI matrix and release
  dependencies. Full native/Android tests, builds and packaging remain in the
  existing release gates before publication; `.factory/release.json` and all
  release scripts are unchanged. No services, release, upload or deployment ran.
