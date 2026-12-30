# Factory reads, actions and background observations

## Contract

UI lists/status read relational facts and previously collected observations.
They must not start Git, execute maintenance, initialize workspaces, enqueue
preparations, take the writer lease, or synchronously probe a provider.

* `desktop_view`: scoped list/context projection. Overview returns
  the complete filtered board in one response, including picker/navigation/counts
  and context selected by its ticket/command IDs. It has no row or page-byte
  limit, accepts no continuation cursor, and returns no previous/next page.
  Desktop and Android replace the board on refresh, without merging old rows.
  Other lists retain their bounded keyset pages. Original inputs, attachments,
  logs and native messages remain on their detail endpoints.
  Concurrent view workers are bounded by the configured reader pool size
  (four by default). A worker holds its slot through encoding, even after
  client disconnect. Waiting two seconds for a free slot returns HTTP 503;
  a failed worker returns HTTP 500.
* Navigation decisions: one `DECISION_FACTS_SQL` over selected commands. Latest
  versions and genuine user boundaries are selected together. Only stopped
  assistant text and completed `factory_turn_signal` input are evaluated, using
  the shared Markdown decision rule. Idle/completion does not dismiss an offer.
  A summary anchored before a newer genuine user message cannot reinstate it.
  Child sessions and Factory signal messages cannot replace the genuine boundary.
* Overview delivery rows contain the latest active delivery metadata per selected
  command, not queued text or terminal history. Error/question previews are
  bounded before transfer. Explicit session delivery reads retain the full content.
  Attachment names are loaded in one set-based query, not one query per input.
* Observed token counters are deduplicated and attributed in SQL. Only grouped
  session/execution counters cross the adapter boundary. Native user ordering,
  latest-command precedence, invalid per-message sums and saturating totals
  retain their previous semantics.
* `indexed_desktop_response`: one store call. An oversized Intent-list page shrinks
  **in memory**, retaining common metadata and its correct keyset edge. No SQL,
  navigation, token or Git recomputation is permitted inside the byte retry.
* `sync_projects`: read lease only. Runner-local sources are scoped before
  loading project settings. Managed/external projects remain available to every
  eligible runner, as required for automatic scheduling.
* `open_project_merger`: read transaction only, despite the compatibility route's
  POST method/name. Initialization is the idempotent
  `prepare_project_merger_step`, not a side effect of polling.
* Integrator tasks and release history have 32-entry keyset pages, with older
  history controls in both clients. Cleanup cutoffs exclude retired task rows
  before loading them. Task ownership is `integration_merger_commands`, not a
  prompt-prefix join. Selected task progress is loaded in bulk.
* Release GETs never expire releases. The existing independent orchestration
  stage still expires them and automatically retries failures.
* Validation lists/timelines use metadata; full logs use
  `/v1/projects/{id}/validations?run={run}`. Validation metadata can be paged with
  `?before={last-run-id}` (32 entries per page). This does not apply the visual
  timeline cleanup cutoff, so historical runs remain accessible.
* Release lists extract the exact tag announcement inside the bounded SQL page;
  they do not transfer historical logs just to derive a tag. Full release logs
  remain available by release ID.
* Model status and quotas return cached observations, with check timestamps.
  Credential inventory, native authorization and remote quota work run separately.
  Explicit connection/admission actions retain their live checks. Quota caching
  includes the upstream inventory operation and uses single-flight refresh.
  Rebinding fences late status/quota results. Caches contain states, quota
  values and opaque binding identities, never credential values.

## Background processing and concurrency

The observation worker is separate from scheduler orchestration. It retries
after a failed unit without suppressing the other units:

1. `refresh_project_sync_step` reads one project's inputs, performs its Git
   existence check outside all DB leases, then rechecks project revision and sync
   state in a short writer transaction. Only actual changes append events.
2. `refresh_read_observations` walks projects fairly and computes at most eight
   small Git observations per selected project. Each Git process has a three-second
   timeout, is killed/reaped on timeout, and has bounded retained output.
   Results are keyed by project/head/target identities. Changed heads and removed
   targets retire old cache entries. Successful immutable observations are reused;
   failed/interrupted samples retry after 30 seconds.
3. `prepare_project_merger_step` schedules at most one missing preparation,
   rechecking absence, pause and confirmed base inside the transaction.

Observation reads never wake the scheduler or populate the observation cache.
`pending`, `running`, `ready` and `failed` distinguish actual processing states;
missing/failed comparisons are not zero distances or missing scripts.

The PostgreSQL statement wrapper owns the prepared driver handle and borrows its
origin connection. Execution uses that handle on the same connection worker.
It no longer prepares a handle, discards it and then executes the SQL string.
Each connection now retains up to 128 least-recently-used handles, with a 2 MiB
SQL-text budget. Both explicit prepares and `query_row` reuse these handles across
read leases; results and bind values are never cached. Read transaction boundaries
and pool health checks preserve the cache. Other batches clear it before execution
so schema/session changes cannot reuse obsolete handles. Failed prepares are not
inserted, and replacement connections start empty.
Writer serialization for mutation statements is unchanged.

## SQL/index review

No speculative performance indexes were added without production plans.

| Selection | Existing access path / change |
|---|---|
| Root/continuation membership | Root primary-key lookup UNION `command_agents_root(continuation_root,command_id)`; avoids cross-table COALESCE filtering over all commands |
| Selected chat versions | `archive_command`, `archive_message_version`; restrict command IDs before latest-version selection |
| Native facts and signal scalars | Native relation sequence/position keys; no native layout reconstruction or output/attachment/reasoning projection |
| Token observations | Selected roots, indexed continuation lookup, lateral primary-key sequence lookup, native-message deduplication, grouped counters |
| Delivery attachments | One selected sequence array using the existing attachment sequence key |
| Release pages | Existing project/history ordering, exclusive stable rowid boundary; only 33 candidates |
| Integrator tasks | Project/sequence keyset, SQL cleanup cutoff, at most 33 candidates |
| Merger ownership | Schema 143 makes ownership a normalized relationship. Primary/unique keys enforce membership uniqueness and one integration per command; they are integrity constraints, not speculative secondary performance indexes |

Schema 143 converts the exact legacy prompt ownership encoding once during
migration; it never alters prompts or original histories. Runtime writes supply
the relationship explicitly in the command transaction.

Production `EXPLAIN (ANALYZE, BUFFERS)` is intentionally not run by tests. After
authorization, check the selected-command decision query, token aggregate,
validation latest-result lateral lookups, and release/integration keysets against
the real cardinalities. In particular, do not add a blanket validation
`(ticket_id,rowid)` index without checking existing selectivity and the plan.

## Diagnostics

Enable `FACTORY_READ_DIAGNOSTICS=1` in an authorized environment. The emitted
`factory_read_timing` records contain only static operation names and numbers:
total server work including gate/worker wait, pool wait, SQL calls/time, prepare
calls/time, navigation, decision checking, tokens, serialization, serialized bytes
and size retries.
SQL calls are adapter calls, including transaction batches, not guessed protocol
round-trips. SQL time includes the connection-worker round trip. Phase times
overlap (e.g. SQL inside navigation); do not sum them into total time.

`factory_read_work` separately records Git observation and provider refresh
duration/success. No query text, bind arguments, prompts, logs, URLs, credential values
or provider response content is logged. Timing output is diagnostic, not business
status and not an execution history.

## Offline before/after comparison (2026-12-19)

The user explicitly selected the offline baseline. No Factory service, test
database, user GUI or production request was started for these measurements.

Reproduce:

```sh
cargo run --locked --offline -p factory-protocol --example read_projection_benchmark
```

Environment: Linux runner, Rust 1.98.0, debug profile. The controlled adapter
fixture has 24 chats × 12 assistant messages, 32 KiB tool outputs, text/turn
signals and 9,639,980 bytes of native relational payload. Both implementations
are warmed first and produce identical decisions. The legacy branch calls the
real native reconstruction and decision functions; the projection branch calls
the shared decision rule using only the required assistant facts. Serialization
of the decision result is included. This is a **CPU/adapter microbenchmark**,
not an HTTP, SQL, query-plan or whole-Overview benchmark.

| Concurrent clients | Path | Samples | p50 ms | p95 ms | Decision response bytes |
|---:|---|---:|---:|---:|---:|
| 1 | Native reconstruction | 20 | 22.882 | 23.311 | 129 |
| 1 | Required facts | 20 | 0.091 | 0.098 | 129 |
| 4 | Native reconstruction | 80 | 22.777 | 23.509 | 129 |
| 4 | Required facts | 80 | 0.085 | 0.090 | 129 |

The source-level before/after differences are independently guarded:

* completed decisions: one turn query plus per-chat header/native-layout loads
  → one set-based facts query (no per-chat query chain);
* attachments: delivery query plus one attachment query per row → one delivery
  query plus at most one set-based attachment query (none for metadata);
* statement execution: explicit prepare followed by string execution → one
  prepare and reuse of its connection-bound handle;
* list-page size budget: up to five complete store computations → one computation,
  reserializing smaller list projections only;
* Overview: continuation requests and client-side context merging → one complete
  scoped board response, without page-size or page-byte truncation.

Actual HTTP request p50/p95, SQL execution counts/plans, whole-Overview response
sizes and server/network/parallel-client end-to-end effects require a separately
authorized existing Factory and the same representative project before/after.
They are **not inferred** from this microbenchmark. In particular, this report
does not claim that the reported production regression has already been measured
away or that whole-request p95 ≤ 100 ms has been established.

Next measurement step after authorization: retain the same data/commit heads and
client query settings, warm both revisions, capture the numeric diagnostics for
the same bounded request sample with one then four clients, report server and
network timings separately, and inspect targeted plans. p95 ≤ 100 ms remains the
proposed warm-server target, to be fixed against those representative conditions.

## Follow-up: repeated Overview opening

Code inspection after the continued latency report found a pagination regression:
the Overview visibility predicate was inside `if let Some(overview_counts)`.
Negotiated continuation pages omit these counts, inadvertently broadening their
membership to include non-Overview states. Desktop and Android both await every
transport page before publishing the board. Once a board exceeds 25 visible rows,
the extra hidden rows could therefore cause additional serial requests and command,
decision, and token work on each reopening. Membership is now constructed before
the optional count branch, identically for the first page and every continuation.
The separate Intent/history list remains unrestricted by Overview visibility.

Two other repeated-request costs were removed:

* Previously every explicit prepare created a new server statement, and
  `query_row` used the driver's string path. Warm connection-local handles now
  avoid that preparation work without caching or delaying any status updates.
* Token version selection previously expanded `archive_messages` into a native
  header join **before** its `MAX(sequence)` aggregation. It now groups only
  indexed envelopes for each selected command. Native scalar expansion happens
  only at the subsequent sequence-keyed lookup. Deduplication, native ordering,
  user-turn attribution and numeric validation are unchanged.

Offline regression tests check first/continuation membership (project-wide and
global, with/without search), preservation of history access, handle reuse,
connection isolation, LRU/byte limits, and native-free version selection.
These are structural/work-count fixes, not a new HTTP timing measurement.
The earlier microbenchmark does not measure them. Real repeated-open p50/p95,
response bytes, SQL counts and parallel-client effects still need the authorized
same-data server/client capture described above; no production speedup or
100 ms p95 is asserted by these offline checks.

Follow-up validation: `cargo test --locked --offline -p factoryd --lib stateless_`
passed all 217 tests. `python3 scripts/preflight.py` passed (15 read-boundary
tests, 11 API tests, syntax/contracts). `git diff --check` passed. Commands used
the installed Rust 1.98 toolchain's `bin` directory on `PATH`; no service,
database or user GUI was started.

## Regression protection

Earlier implementation checks in the assigned worktree (follow-up results above):

| Check | Result |
|---|---|
| `python3 scripts/preflight.py` | Passed, including 13 read-boundary and 11 API contract tests |
| `python3 scripts/test-preflight.py` | 36 passed |
| `cargo check --locked --offline --workspace --all-targets` | Passed; existing Rust 1.98 float-literal fallback warning in `factory-gui/src/ai_providers.rs:172` |
| `cargo test --locked --offline -p factoryd --lib stateless_` | 207 passed |
| `cargo test --locked --offline -p factory-protocol --lib` | 50 passed |
| Focused GUI Integrator / model settings / releases / sync tests | 22 / 24 / 13 / 27 passed |
| Android `:app:testDebugUnitTest :app:compileDebugJavaWithJavac` | 207 tests passed; Java compilation passed |
| Staged and working-tree `git diff --check` | Passed |

This runner has installed Rust 1.98 binaries but no usable rustup default/manifest;
checks used its toolchain `bin` directory on `PATH`, without changing global
toolchain configuration. Android used the existing SDK through `ANDROID_HOME`.

`scripts/preflight.py` runs `scripts/test-read-boundaries.py` in its normal quick,
integration and source-CI paths. These contracts reject hidden maintenance,
initialization, native-layout navigation, string reexecution of prepared
statements, DB recomputation inside the size loop, unbounded historical task
reads and synchronous provider inventory in status requests.

Database-free Rust tests cover native/fact decision parity, user supersession
versus idle/completion, both keyset directions when shrinking pages, immutable
observation identity, retry backoff and quota single-flight/rebinding races.
Desktop and Android retain separate explicit detail/log views and expose the
same older-history actions. No test creates a database or starts a Factory.

The stateless suite contained one stale recovery expectation: it expected a
timer to authorize another model diagnosis although the existing
`reevaluate_recovery` explicitly rejects that. Its assertions now protect the
existing causal-work rule; the infrastructure retry test and implementation
remain unchanged.
