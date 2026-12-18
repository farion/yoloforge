# Release c6fb89d7: maintenance inspection

Input: `factory_project_merge=43460f3e0de964e0730faece423258c0cf2d3a3d`.

The retained tail ends with `Release failed: Factory nicht erreichbar`.
`crates/factory-protocol/src/client.rs:54` maps that message to
`ClientError::Transport`; it is not a Gradle lint diagnostic. The tail does not
identify the underlying network outage or show Android lint completion.

The current execution path in `crates/factory-runner/src/releases.rs:313-363`
already retries transient reporting failures with one receipt and payload,
at most three attempts within 30 seconds. It never retries release execution.
This historical output establishes no additional defect requiring a code repair.

Inspected the Rust 2021/Node/Android preflight, the 28-second integration
watchdog, fresh and resumed exact-commit release authorization, and CI
platform/package publication dependencies. No scripts, checks or release input
contracts were changed. Existing run history remains intact.

This is a diagnosis-only commit, not a new technical fix. No tests were repeated,
services started, release rerun, push, tag, upload or deployment performed.
