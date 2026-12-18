# Release 01b49e5e-bf5e-4fc2-a7bb-8a31eb7bddee: direct runner recognition

Candidate: `c8df4378bcfede0265d4f80c571b0ce1be7ee997`.
Signing input and Play tooling setup succeeded; direct-runner precheck rejected
the process before release preparation. No release was retried.

The old check combined executable basename and runner ID into one generic
mismatch. It rejected Linux's `/proc/PID/exe` `factory-runner (deleted)` name
after an atomic rebuild/replacement, and supported only the split `--id VALUE`
form although the Rust Clap CLI also accepts `--id=VALUE`. Both valid cases are
covered by inert fixtures; the original process is not available in this
maintenance environment to distinguish which triggered the combined diagnostic.

The repair removes the exact Linux annotation only when the executable inode
has zero links. The recovered path must still be named `factory-runner` and
must not be a symlink. Both CLI forms require exactly one matching ID; duplicate,
missing or different IDs remain rejected. Parent-process verification, writable
destination checks, pidfd targeting and original argv/environment/cwd recovery
remain intact. Precheck and failed identity checks now close their pidfds.

Verification:

- Direct-runner offline fixtures cover both ID forms, wrong/duplicate IDs,
  deleted inode recognition and rejection, symlink rejection, parent mismatch,
  precheck without mutation, inert scheduling and staging-copy failure.
- 30 preflight tooling tests and the bounded integration gate passed (11 API
  tests). Bash entrypoint syntax and `git diff --check` passed.

The release input manifest, certificate pin, full native/Android release gates,
CI platform builds, tests and packaging checks, systemd deployment path and
28-second integration watchdog are unchanged. No processes were signalled or
restarted; no services, builds, downloads, uploads, deployments, tags or pushes
were started. Existing release history remains unchanged.
