# PR #12: implementation prepared, merge pending

Source: https://github.com/farion/yoloforge/pull/12 (Sven Sieber),
head `25c8d084ae9c43a9c8e0498e5a21102c75ce4665`.
PR commits: `2fa1bd02` and `25c8d084`.

The SDK dependency/lockfile, eight local platform-package overrides, embedded
stub, nested private runtime directory handling and both Docker COPY changes
are taken from the PR. Existing worktree changes were absent.

Adaptations for the current base:

- Use migration **138**, since 136 and 137 already exist. Preserve those
  migrations and install the new constraint after schema 137.
- Replace the PR's PostgreSQL regression with
  `stateless_every_explained_blocker_fits_the_database_rule`. It compares the
  explanation match arms with the actual migration's constraint, checks that
  the old constraint is replaced and that the migration is registered.
  The existing local/CI `factoryd --lib stateless_` gate selects it.
- Test SDK pin, all eight locked stub resolutions, embedded stub and both
  container recipes. Extend the fake-installer test to check the private
  nested stub without installing dependencies or starting a service.

No PostgreSQL, Factory or OpenCode server is started by these tests.
No release, tag, push or merge is performed by this implementation.

## Merger requirement

After review, the Factory Merger must create the actual merge commit and run
`python3 scripts/preflight.py --commit <Merge-Commit>` successfully **before**
any push. A check of the implementation commit is not a substitute for checking
that final merge commit. Do not create a release.

This runner has Rust 1.98.0 in `/home/frre/.rustup`; its isolated HOME has no
default toolchain. Tests use `RUSTUP_HOME=/home/frre/.rustup` and
`RUSTUP_TOOLCHAIN=1.98.0` without modifying global toolchain settings.

Focused tests passed:

- `cargo test --locked -p factory-opencode --lib isolated_runtime::tests`:
  6 passed.
- `cargo test --locked -p factoryd --lib stateless_every_explained_blocker_fits_the_database_rule`:
  1 passed.

Logs: `.factory/pr12-runtime-tests.log`, `.factory/pr12-blocker-tests.log`,
`.factory/pr12-preflight.log` and `.factory/pr12-commit-preflight.log`.
