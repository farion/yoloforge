# Release 00f613fb-f489-401a-96ac-d81f0be3cce9: Android signing inputs

Candidate: `848252f8483acc6fee505596fe56451be891b357`.
The original log reports successful full preflight and native release build,
then a missing `/home/frre/.local/share/yoloforge/signing/android/signing.json`
after release preparation/tagging. Play publishing and rs9tm deployment were
selected; neither was reached by this failure.

`android-release.py` only read its local signing directory even though Gradle
already supports explicit signing environment variables. It now resolves the
existing keystore/alias/password environment, with explicit `--signing-dir`
taking precedence and the existing XDG directory remaining the default.
Partial environments fail closed; absolute environment keystore paths preserve
the identity across immutable archive build directories. Missing or malformed
inputs give an actionable error without a traceback or secret contents.

Factory now runs `--check-signing` before dependency setup, version commits,
gates and tags on both new and resumed releases, for every target. This checks
input availability only: actual signing, release lint, APK/AAB verification and
the pinned certificate checks remain mandatory and unchanged. No key is created,
replaced, copied or fetched. The runner must have the existing pinned identity;
the Google Play service-account credential cannot supply it.

The `.factory/release.json` input contract, 28-second integration watchdog,
full release checks, platform matrix and package checks remain unchanged.
Existing run history and tags were not modified. No release was retried and no
test services, downloads, uploads, deployments, tags or pushes were started.

Verification:

- Six Android signing tests passed: directory, XDG, environment, precedence, partial and
  malformed configuration, absent key/password, no creation, secret-safe errors,
  relative-path rejection, and inert CLI checks.
- Seven Play release tests passed: setup success/failure, both new/resumed paths, non-Play
  targets, and missing signing inputs stopping before preparation or downloads.
- All 30 preflight tooling regressions and the bounded integration gate passed
  (including 11 API tests). Bash syntax checks and `git diff --check` passed.

Actual Android/Rust builds and cryptographic signing were not run in this
maintenance environment; all signing fixtures are inert, not real keys.
