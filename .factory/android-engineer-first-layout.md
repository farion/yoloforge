# Android: crash while opening the Project Engineer

## Cause

The existing emulator's crash buffer contained a fatal main-thread
`IndexOutOfBoundsException: Index 1 out of bounds for length 1` from
`androidx.compose.foundation.lazy.layout.AwaitFirstLayoutModifier.onGloballyPositioned`
(`AwaitFirstLayoutModifier.kt:68`).

Compose Foundation 1.9.4 iterates its mutable list of first-layout continuations
with `fastForEach`. Resuming a continuation on `Dispatchers.Main.immediate`
removes that continuation in `waitForFirstLayout`'s `finally` block. With two
pending requests, the loop subsequently accesses an index that no longer exists.
This is a first-layout synchronization failure, not a Factory/Runner request
failure.

## Correction

`android/app/build.gradle` uses Compose BOM 2026.01.00 (Foundation/UI/Runtime
1.10.1), aligned for production and instrumentation. The upstream first-layout
implementation uses `CompletableDeferred` rather than iterating the mutable
continuation list. No exception suppression, delays, or disabled scrolling.

The updated Compose lint also required `stringResource` for the transcript
notice heading so configuration changes invalidate the resource read.

## Verification

- `FirstLayoutScrollTest` queues two immediate-main scroll requests before
  mounting a lazy row. With the old BOM it fails with the same exception and
  `AwaitFirstLayoutModifier` stack frame as the crash buffer. With the new BOM
  both requests complete.
- The regression test and selected question/session-activity/log UI tests:
  **11 tests, 0 failures**, on the existing Android 17 emulator, using the
  isolated `.smoke` test application. No Factory service or database started.
- Source preflight: **165 Python tests passed**, plus source/contract checks.
- Android unit suite: initially **606/607 passed**. The sole failure was a
  stale `ConnectionHeaderTest` expectation (`OFFLINE` instead of the existing
  `ProjectSync.copyStatus` result `COPY_OFFLINE`). Only that expectation changed;
  the failed method then passed individually. Sync production logic unchanged.
- Debug assembly and lint passed after the resource-call correction.
- Additional `TranscriptNoticeComposeTest` run: the retry/details/dialog test
  passed, but the run aborted in
  `modelTurnAndMarkerFailuresKeepTheExactIntentionalInterruptionContract`
  (`Instrumentation run failed due to Process crashed`). A targeted retry also
  aborted; its device log records the instrumented process exiting with signal
  9 (`Killed`), alongside `am set-debug-app` for the same `.smoke` package.
  The remaining malformed-retry test did not run in those attempts.

## Transcript test follow-up

The model/turn/marker test rebuilt `OpenCodeTranscript` from `AndroidView.update`.
For idle markers the renderer creates a `TranscriptFooterView` and calls
`markOutcome`, reading and writing its Compose state. Running this construction
in the observed update callback makes those internal reads dependencies of the
callback. Recreating the views on invalidation can repeat the construction
instead of reaching an idle frame.

The fixture now keys the native view by the input message and renders once in
`AndroidView.factory`. Only a new message remounts the transcript; details
expansion remains owned by the mounted notice. All interruption, error-color,
message-text and details-button assertions are retained. The test additionally
checks that expanding details does not mount another transcript.

The now-terminating test then exposed an ambiguous text lookup: both the
interrupted-status footer and the notice heading expose "Turn interrupted".
The color assertion now selects the heading without the footer's content
description rather than requiring that label to occur only once.

Final follow-up results on emulator-5580:

- `malformedRetryKeepsItsEntireOriginalPayloadAsTheVisiblePlainFallback` passed
  in the two-method run (`engineer-notice-completed.log`).
- `modelTurnAndMarkerFailuresKeepTheExactIntentionalInterruptionContract`
  passed after the fixture and heading-selector corrections: **1 test,
  0 failures**, including all six model/marker/interruption cases
  (`engineer-notice-final.log`).
- The already-passing retry/details/dialog test was not repeated. All three
  `TranscriptNoticeComposeTest` methods have now passed.
- Android lint passed for the final test changes
  (`engineer-notice-lint.log`). No remaining test blocker.

Logs in this worktree:

- `.factory/engineer-first-layout-before.log`
- `.factory/engineer-first-layout-after.log`
- `.factory/engineer-android-preflight.log`
- `.factory/engineer-android-final-check.log`
- `.factory/engineer-notice-tests.log`
- `.factory/engineer-notice-tests-fixed.log` (targeted retry; speculative fixture
  adjustment was subsequently removed)
- `.factory/engineer-notice-remaining.log` (reproduced the hang; its own test
  process was terminated before running the corrected fixture)
- `.factory/engineer-notice-completed.log`
- `.factory/engineer-notice-final.log`
- `.factory/engineer-notice-lint.log`

No commit, push, merge, branch/tag operation, release, or deployment.
