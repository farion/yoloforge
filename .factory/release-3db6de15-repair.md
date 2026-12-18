# Release 3db6de15-e442-4aab-8b7b-b2eaa5852513 repair

- The recorded run failed in the direct Linux runner precheck, after signing
  input verification and Play tooling installation, before release preparation.
  No release, upload, deployment, or restart was retried during this repair.
- `matches_runner_id` compared launch argument bytes with Factory's serialized
  `RunnerId`. The runner parses a UUID, so compact, uppercase, braced, and URN
  launch spellings can identify the same runner as the canonical release UUID.
  The retained failure log does not include the original launch arguments.
- Compare UUID identity for those supported spellings, still requiring exactly
  one explicit ID. Reject malformed, missing, duplicate, positional, and different
  IDs. Preserve the original argv for restart. Parent, executable, writable
  destination, and pidfd checks remain unchanged.
- Inert regression tests cover UUID spelling equivalence and rejection, proc
  identity, deleted executables, check-only operation, scheduling, and copy
  failure. No processes are restarted or signalled by these tests.
- Validation: 13 local-runner tests and 8 release orchestration/Play tests passed;
  Bash syntax checks passed for the integration, release, local-runner, and local
  deployment scripts. `.factory/validate.sh` passed, including 11 API tests.
- The 28-second integration watchdog, full release preflight, platform/package CI,
  Android certificate checks, and `.factory/release.json` contract are unchanged.
  Existing run history is preserved.
