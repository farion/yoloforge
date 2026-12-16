# Release isolation

Release admission pins the Runner's observed commit, checked against the
confirmed project head. The dispatched job retains that object ID. Execution
reads the script and manifest from it and clones into a private
`.project-releases/<project>/<release>` repository. A later integration or an
in-progress synchronization does not change the pin. The clone explicitly
fetches the pinned object even when it is no longer a branch tip.

The clone has its own branch, index, tags and objects, and no publication remote
to the project cache. Release scripts must publish from this checkout, not write
to the Factory's project cache. Intent execution, review, recovery, chat turns
and target-branch integration therefore do not acquire a release lock. Existing
target-branch writer coordination continues to apply to integrations.

Release scripts are opaque and can choose their publication tags at runtime.
Until they declare narrower publication destinations, releases for the same
project share one tag/publication reservation. Admission and reservation are
atomic in the store transaction. Completion, cancellation and lease expiry
release it; the Desktop and Android release overviews refresh automatically.
Engineer release requests retry through the existing scheduler. An existing
execution directory is never overwritten or reused. Project deletion and
repository reconfiguration remain fenced while a release is active.

Database-free coverage:

- `stateless_release_pins_only_verified_objects`: admission pin validation.
- `releases_discover_and_execute_the_confirmed_snapshot_without_personal_files`:
  a branch advance after admission, independent checkout writes, configuration
  verification and rejection of a second writer to the same execution checkout.
- Desktop `release_admission_reason_tracks_publication_and_automatically_clears`
  and Android `releaseIndicatorUsesRunningHistoryNotProjectBusyFlag`: automatic
  release-start availability and actionable reservation/pause messages.
