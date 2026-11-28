# Project releases

Open **Releases → Release Agent** to create or update the release configuration in the project's target branch. The agent uses the existing checkout and an OpenCode conversation without creating an Intent. It commits configuration changes directly; it should not test them by publishing a real release. Factory does not start a release from a commit or an agent message.

Commit a Bash script at `.factory/release.sh` and, optionally, a manifest at `.factory/release.json`. The runner uses the committed script, not a modified working copy. It runs Bash with the existing checkout as the working directory, using the runner account's existing tools and Git credentials. Release scripts are trusted project code. The runner does not clean, stash, fetch or create a checkout on behalf of a release; the script decides how to handle local changes. A bare repository or a checkout on another branch is not eligible.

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

**New release** pins the committed script and manifest versions. With `runner_selection: true`, choose an available runner with those versions; otherwise Factory selects one. Confirmation starts the run immediately or rejects it—there is no queue. Other project work and releases cannot start while a release is active. The run records its script version, starting commit and whether local changes were present, and the chosen values.

Cancellation does not undo completed steps. If the runner connection is lost, Factory marks the run failed and unlocks the project. The previous script may still be running: check its effects before starting again. Every retry is a separate run.
