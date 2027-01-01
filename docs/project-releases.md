# Project Engineer, validation and releases

Open **Project menu → Project Engineer** (next to the Merger), or use the
Project Engineer link on Releases. This replaces the Release Agent while
retaining its conversation, configuration and history. Desktop and Android
use the same project session and server-owned execution records.

You can send the Engineer a prompt just like a Direct, including while it is
working. Follow-up prompts wait in order without interrupting the active turn
and continue in the same conversation.

The Engineer discovers the actual project's languages, build system, tests and
CI. It automatically creates missing `.factory/release.sh` and
`.factory/validate.sh` entry points and repairs technical script/tooling failures.
It can install tools into the runner-owned `FACTORY_PROJECT_CACHE`, shared by
Engineer work, validation and releases. System-wide installations need user
permission. Setup does not start PostgreSQL, Docker or other test services.
Committed Engineer changes enter integration without a separate review.

## Integration validation

Only Intent integration requests project validation. Ordinary synchronization,
including Git conflict resolution, never starts the script. The Merger creates
the first merged Intent candidate without holding up other updates to `main`.
A project Runner with `project-checks-v1` receives the pinned commit and executes
`bash .factory/validate.sh` in a separate checkout. Neither the personal checkout
nor its index is modified.

The script receives `FACTORY_VALIDATION_COMMIT`, `FACTORY_VALIDATION_ID`,
`FACTORY_VALIDATION_RUNNER_ID` and `FACTORY_PROJECT_CACHE`. Exit 0 records success
for that exact candidate, provided the validator left the commit and tracked source
unchanged. Exit 2 identifies tooling/setup failure; other nonzero exits require
diagnosis. Output is streamed with retry-safe byte offsets. Registrations and
leases fence delayed results; interrupted attempts remain in history.
The Runner has a 75-minute outer limit for the full job;
losing its lease stops its process group instead of continuing silently.

YoloForge's `.factory/validate.sh` checks generated OpenAPI and intent-state
files and API contracts, alongside an offline compiler check of all
`factory-core` targets. Compiler warnings in that package fail validation.
The 28-second watchdog covers both branches, including tool startup and a
fresh Rust build directory, with margin for a 30-second total budget. Cargo
dependencies must already be cached. Runner selection and checkout preparation
are separate. Before tagging, the local release runs the full service-free
preflight and optimized native builds for the exact release commit by default. GitHub
additionally checks platform builds and release packages.

Failures automatically reach the Engineer. It repairs tooling and scripts, never
weakens tests to obtain a green result. Product defects go back to the Merger.
Conflicting script repairs also reach the Merger, with both commits retained and
mandatory ancestry checks. There is at most one validation per Intent. A repair
or a merge onto a newer `main` does not start another run. The recorded result
always identifies the tested commit, even if a different commit lands in `main`.

Merger timelines show validation as petrol deterministic blocks: command, exact
commit, Runner, elapsed time, exit code, output and the next automatic action.
The Project Engineer conversation is linked from the run. The same petrol bar
marks Factory handoffs and automated prompts in the timeline, and dispatches
in the Intent history. It identifies a Factory order, not success; the status
text still identifies success, failure and waiting. Direct user prompts keep
their blue marker.

The `release-agent` role, `release_agent` wire flag and legacy HTTP route remain
compatibility identifiers for the same retained session, not a second agent.
Database migration 100 adds typed execution and request relations; it does not
recreate or delete existing sessions.

## Releases

### YoloForge deployment targets

Start YoloForge releases on the **Laptop/Linux** Runner, not on Windows.
The shared manifest supplies Desktop and Android with these checkboxes, in order:

- **Deploy Factory on RS9TM**
- **Deploy Runner and GUI on Laptop/Linux**
- **Deploy Runner and GUI on Windows**
- **Deploy on Google Play**
- **Push to Github**
- **Skip Tests**

Existing attribute keys remain compatible. The optional `RESUME_TAG` field
continues to retry a selected release without creating a new version.

The Linux desktop target builds both `factory-runner` and `yoloforge-gui`.
It updates the executing Runner through the existing direct-process/systemd
handoff and updates the actual running GUI installation. SDL's normal quit
event preserves GUI settings and drafts; the GUI is reopened with its original
arguments, working directory and desktop environment. If the GUI is closed,
its installed executable beside the Runner (or in `~/.local/bin`) is updated
without opening it. Local updates are scheduled last, after remote deployment
has finished, so the executing Runner stays available for the release.

The Windows target uses the Laptop account's existing **`ssh win`** setup
(noninteractive authentication and a trusted host key must already work).
Git, Rust x64 MSVC, Visual Studio C++ Build Tools, Windows SDK and PowerShell's
ScheduledTasks module must be available on Windows. The GUI must be open in the
same Windows user's interactive desktop and manage the Windows Runner.
The release transfers the exact commit using native Git into a dedicated bare
repository under `%LOCALAPPDATA%/YoloForge/releases`, then builds from a private
checkout using the existing Windows toolchain setup. It never checks out,
cleans or changes the personal Windows repository. Cargo outputs, logs and
immutable release artifacts stay outside the source checkout. Both executable
hashes are checked during the release gate and again before installation.

An interactive, non-elevated scheduled task closes the Windows GUI normally,
replaces the two installed executables, and invokes the new GUI's
`--restart-local-runners` deployment entry point. That entry point reuses the
normal authenticated Runner control, catalog locking, draining and confirmed
restart, preserving Runner identity, credentials, journals and workspaces.
It does not restart a local Factory or bypass a failed restart. The GUI is
reopened in the interactive desktop, not in the SSH session. The temporary
scheduled task is unregistered; job results remain in the release cache for
diagnosis. Windows deployment finishes before any local self-update is queued.

YoloForge stages temporary release files and credentials in a private,
per-run directory under `FACTORY_PROJECT_CACHE`, not in the host's shared
temporary filesystem. Release tooling uses that directory as its temporary
root, and the release script removes it on exit.

YoloForge also offers **Push to Github** (`PUSH_GITHUB`,
off by default), usable alone or alongside deployment targets. It atomically
pushes the selected release commit to `main` and its exact `vX.Y.Z` tag to
`https://github.com/farion/yoloforge.git`; it does not push other local tags,
force-push, or publish a GitHub Release. `RESUME_TAG` supports retrying a failed
push. Before preparing a new release, the private release checkout fetches
GitHub `main` and all missing tags, then merges `main` using native Git.
Existing local tags are excluded using negative fetch refspecs: even differing
historical tag objects stay unchanged and do not block preparation.
Version selection therefore includes local and already published
versions, and release checks/builds include the merged source. Fetch failures
and merge conflicts stop before versioning/tagging. Resuming never merges or changes the
selected release. A conflicting remote branch or tag at push time (including
concurrent publication) fails rather than overwriting it.
The push always runs `python3 scripts/preflight.py --commit <release-commit>`,
even when **Skip Tests** is selected. Push happens before deployment.

The manifest declares `GITHUB_USERNAME` as a value and `GITHUB_TOKEN` as a
secret. Grant the release workflow access to both (and the project access
for Factory-scoped entries). Factory supplies them as
`FACTORY_INPUT_GITHUB_USERNAME` and `FACTORY_INPUT_GITHUB_TOKEN` on the selected
runner; no local GitHub login is needed. The token needs repository Contents
write permission, subject to GitHub branch protection. Credentials are kept
out of Git arguments, persistent Git configuration and logs; temporary
credential files are removed on success or failure. Missing credentials fail
before release preparation only when the push option is selected.

YoloForge's release form offers **Skip Tests** (off by default). Selecting it
skips the local preflight checks and Android release lint, not compilation,
artifact integrity checks or Android signing/certificate checks. The selection
also applies when resuming an existing tag. A release gate run with skipped tests
cannot satisfy a later request that requires tests.

Only selected deployment products are built. Google Play builds only the signed
AAB, not an unused APK or debug APK. Native release checks keep domain tests and
the core warning gate without an additional all-targets metadata compilation.
Desktop-only releases do not compile server tests. Packaging and deployment reuse
the native gate's immutable artifacts; host and container Runner builds remain
separate because their toolchains and ABIs can differ.

Commit a Bash script at `.factory/release.sh` and, optionally, a manifest at
`.factory/release.json`. Release scripts are trusted project code and use the
Runner account's existing tools and credentials.

All projects use the same release path; there are no project modes. Runners advertising
`project-release-snapshots-v1` discover committed scripts in their synchronized,
confirmed project cache. Each release gets its own Runner-owned checkout on the project
branch, pinned to the confirmed commit. Personal mirrors, their index and local
changes are never used or modified. Execution checkouts are retained under
`.project-releases/<project>/<release>` in the Runner workspace, including on
failure, so tags and partial release artifacts remain available for diagnosis.
The internal cache is not configured as a publication remote. Scripts must use
their explicitly configured publishing destinations.

Example manifest:

```json
{
  "runner_selection": false,
  "attributes": [
    { "key": "VERSION", "label": "Version", "kind": "text", "required": true },
    { "key": "PREVIEW", "label": "Preview only", "kind": "checkbox", "default": true },
    { "key": "RETRIES", "label": "Retries", "kind": "number", "default": 0 },
    { "key": "CHANNEL", "label": "Channel", "kind": "choice", "options": ["beta", "stable"], "default": "beta" }
  ]
}
```

Use uppercase keys starting with a letter and containing only letters, digits and underscores. The runner passes values as environment variables such as `FACTORY_RELEASE_VERSION`; quote expansions in Bash. Missing optional values are unset. Checkboxes have values `true` or `false`, and `required` means that a value must be present, not that the box must be checked. `FACTORY_RELEASE_ID` and `FACTORY_RELEASE_RUNNER_ID` are reserved. An exit code of zero marks the run successful; any nonzero exit marks it failed. Avoid printing secrets: standard output and standard error are retained in the release log (latest 1 MiB).

### Values, Secrets and GitHub publishing

In **Values and Secrets**, create normal values or replace stored secrets. Keys
are unique across both types within a scope. Factory entries are administered on
desktop; project entries can also be managed on Android. A project entry with
the same key always takes precedence, even if its type differs or the consumer
has no access. There is no fallback. Grant access to each consumer explicitly.
For a Factory entry, also grant access to the project. Secrets are encrypted
using the Factory's private `<database-path>.values-key` file; the settings UI
never receives their contents.

For example, add these fields to the committed release manifest:

```json
{
  "inputs": [{ "key": "DEPLOY_CHANNEL", "kind": "value" }],
  "github_publish": {
    "tag": { "key": "RELEASE_TAG", "kind": "value" },
    "token": { "key": "GITHUB_RELEASE_TOKEN", "kind": "secret" }
  }
}
```

Grant the `release` workflow access to all three keys. Manifest `inputs` may
declare normal values or secrets; only those granted inputs are passed to the
selected runner as `FACTORY_INPUT_<key>` for the committed script. Use a
trusted runner, keep secrets out of command arguments and logs, and remove any
temporary credential files. The script in this example receives only
`FACTORY_INPUT_DEPLOY_CHANNEL`; `github_publish` is a separate step, run
by Factory after the script succeeds. It publishes an existing draft for the
configured `vX.Y.Z` tag, in the project's configured GitHub repository. The
tag must be pushed and the draft prepared first. Use a token scoped to the
repository with Contents write access. Publishing an already published release
is a no-op. The token never reaches the runner or release log. Omit
`github_publish` for workflows that should not publish, including previews.

Managed agents can list granted key metadata and read granted normal values.
Only the Release Agent (`release-agent`) can use a granted secret with
`factory_publish_github_release`. This tool does not read secrets or accept a
repository URL.

**New release** pins the committed script and manifest versions. With `runner_selection: true`, choose an available runner with those versions; otherwise Factory selects one. Admission verifies the Runner observation against the confirmed project commit, script and manifest. It retries synchronization, listener transitions and restart reservations for up to 15 seconds; configuration changes require review of the refreshed form, retaining compatible inputs on Desktop and Android. Errors distinguish missing/invalid configuration, changed script or manifest, synchronization delays and restart reservations.

Runner observations remain available across individual release polls for up to 30 seconds, bound to the current registration and connection. An admitted job bridges a closed poll and is delivered once on the next poll. The initial execution lease allows 30 seconds for this transition; acknowledged execution uses the normal 7-second heartbeat lease. Release admission continues after an HTTP caller disconnects, and retries with the same request ID return the same receipt. There is no general release backlog: another release still blocks admission until it finishes. The run records its script version, starting commit and whether local changes were present, and the chosen values.

An explicit release request in Engineer chat uses the same deterministic
execution. The Engineer collects necessary manifest inputs and submits a typed
`FACTORY_RELEASE_REQUEST:{...}` control line in its completed turn. The turn ID
is the release request ID, so a replay cannot create another release. Chat
requests are durable while integration validation or project work is finishing.
Release execution uses the observed, confirmed project commit and checks it
again before launching the script. It is not started merely by committing a
script or mentioning a release in ordinary chat.

Cancellation does not undo completed steps. If the runner connection is lost, Factory marks the run failed and unlocks the project. The previous script may still be running: check its effects before starting again. Every retry is a separate run.

Failed releases automatically reach the Engineer for diagnosis. It must reconcile
existing tags, uploads and deployment effects before requesting a retry; automatic
repair is not permission to repeat publication blindly. The original run and log
remain visible in Releases, with a link to the Engineer.
