# PostgreSQL access

Factory SQL uses `tokio-postgres` and `deadpool-postgres`, without an ORM.
Existing databases and upgrade migrations are unchanged.

## Removed

- Per-connection SQL worker threads, boxed SQL jobs and synchronous request/result
  channels, including the row-stream channel.
- The project statement cache, textual array escaping, generic text-protocol
  scalar encoding, custom NUMERIC binary decoder and NULL-probe decoder.
- The r2d2 manager and direct `postgres`/`r2d2` dependencies.

Deadpool owns connection creation, native driver tasks, pool capacity and
statement caches. Native transactions/savepoints own commit and rollback.
Rows and streams are decoded by PostgreSQL's native `FromSql` implementations.
`pg_bigdecimal` supplies the exact NUMERIC codec; its transitive `postgres`
dependency is used for shared PostgreSQL types, not synchronous SQL access.

## Remaining Factory rules

- The synchronous Store API runs its existing blocking jobs unchanged. A shared
  Tokio I/O runtime and `futures-executor::block_on` drive library futures at that
  boundary. There is no SQL job queue, per-connection executor, or second access
  path. Request cancellation does not detach an in-progress Store commit from
  its post-commit callbacks.
- Foreground capacity remains split between workflow writers and readers.
  Observation capacity is two connections; desktop observation and projection
  each have their own single-connection pool. Background workflow writes use
  projection capacity and the same durable-schema advisory lock.
- Writer leases retain the session advisory lock over the entire existing
  read/modify/write critical section. Native READ COMMITTED workflow
  transactions also retain the advisory transaction lock and commit ordering.
  Projection snapshots use REPEATABLE READ; projection acknowledgements and
  observations use READ COMMITTED.
- Read callers explicitly hold native REPEATABLE READ / READ ONLY transactions.
  Their scope matches the previous automatic read-lease snapshot. Early release
  sites release both the snapshot and its underlying lease.
- Native transaction drops enqueue rollback. Before returning a lease, a
  rollback/unlock barrier completes preceding work and releases session locks.
  Failed cleanup, ambiguous commits and unwinding detach/close the native pool
  object instead of recycling it. Notification callbacks run only after native
  commit succeeds; nested journal savepoints never publish outer-commit work.
- Runtime-described relational writers still need heterogeneous parameters.
  Their small typed value boundary selects checked native scalar/array codecs.
  SQL NULL, empty bytea, nullable arrays and literal `"NULL"` stay distinct.
  Unsigned values never narrow through i64; NUMERIC decoding rejects fractional,
  nonfinite and out-of-range values rather than rounding. Integer result-width
  checks preserve the Store's public types across existing SQL integer widths.
- TLS uses the existing native TLS connector and URL configuration. The default
  connect timeout remains ten seconds, without replacing an explicit URL
  timeout; sessions retain `synchronous_commit=on` and their runtime search path.
  LISTEN notifications are handled by native asynchronous connection polling.

## Offline checks

`cargo test -p factoryd --lib stateless_` covers native parameter round trips,
unsigned limits, exact NUMERIC values/fractions, native array/bytea/NULL behavior,
reserved-capacity acquisition/cancellation, discard, transaction pending-work
restoration and commit callback ordering. Fake pool resources never open a
database connection. Database-backed fixtures remain available but are not run
by these checks or the project preflight.
