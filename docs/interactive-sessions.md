# Interactive OpenCode sessions

## Execution and identity

Engineer and Chat continue through the existing Direct FIFO. Interactive
Implementer input continues through the existing session prompt queue. Request
IDs, command IDs, ownership epochs, session roots and native message IDs stay
unchanged. Neither accepting a follow-up nor reconnecting interrupts a turn.

`factory-opencode::admission` owns the shared read-before-send reconciliation
and text/image/file identity checks. Runner materialization and Factory-native
attachments are explicit input policies of that same protocol. A failed
observation propagates to the executor's existing retry loop, never to an
assumption that a message is absent.

`factory-opencode::interactive` owns:

* Resuming the oldest eligible inbox input using its existing message ID.
  Repeated PATCH requests recover a lost wake acknowledgement or service
  restart without another prompt POST. Active turns and native forms/permissions
  prevent waking an input.
* Reading the exact prompt, inbox, forms, permissions, assistant result, native
  session and active execution. Terminal classifications require a second
  complete observation; mismatched observations trigger another reconciliation.
* Matching terminal session timestamps or a completed assistant receipt to
  the current prompt, excluding previous results and newer busy transitions.
* Settling a stopped execution after the native projections have had 30 seconds
  from the first idle observation to settle. The Factory reuses its durable
  blocker/retry deadline; the Runner retains its existing idle-observation
  fence. A real result arriving during this interval is adopted instead.
  This produces an interruption/failure, **never success inferred
  from inactivity**. It does not replay the stopped prompt. Existing queued
  requests continue in the same session through normal FIFO admission.

The former Engineer exclusion from inactive-turn settlement is gone. Native
receipts are reconciled even if the Factory admission response was lost.
An admitted message missing from both native projections remains a concrete
native-read recovery condition; it is not replayed or replaced by a new request.
Missing existing sessions are retried, not recreated to release the queue.

## Status projection

`Snapshot.session_states` is computed by `factory-protocol::interactive` from
the current relational command, question, delivery and Direct queue records.
It is a response projection, not a persisted duplicate state machine.
Both clients consume its typed operating states before native idle markers.
Overview pagination retains this map.

Pending accepted work is preparing, delivering, waiting on the current turn,
working, awaiting input, finalizing, recovering or retrying a concrete error.
Only terminal commands without accepted follow-ups can become idle.
`Direct.queue_wait.current_turn` also makes deferred Direct input visible
before a new command exists. Git capture/publication and admission retry
fences continue to outrank native inactivity.

Desktop and Android tests use the same
`shared/interactive-session-states.json` protocol fixtures. Desktop checks
German and English labels; native message content remains untouched.

## Conversational completion and background delivery

Runner Chats, Intent discussions and manually continued Implementer turns
release their native session after local finalization and a terminal Factory
result receipt. They do not wait for remote archive, attachment or Git-bundle
delivery. Initial workspace preparation and explicit review/integration keep
their own safety checks.

Before reporting that receipt, the Runner captures the idle native session
and its child sessions into an immutable local SQLite archive. It uses the
existing typed native archive adapter and spools media before another turn
can change the worktree. Pre-send failures capture an empty archive instead
of reading an older turn. Local capture failures retain the turn and report
the concrete error for automatic retry.

The existing archive backfill worker sends bounded pages from this immutable
source, retaining the exact delivery outbox across lost receipts and restarts.
It does not reread the continuing native conversation. Archive delivery owns
only the old command, not the live session or stream, so slow transfers cannot
block the next command. Snapshot conversion still waits for the required bundle;
ordinary chat input does not. Input purges include the local archive source.

## Role-specific responsibilities

Agent instructions, permissions, models, MCP access, repository choice,
attention metadata, handoff and review/release policy remain with their current
roles. In particular:

* Engineer Git capture stays on the Factory executor. Failed captures retain
  the publication fence and retry automatically. Staged, unstaged and untracked
  files remain in the persistent checkout.
* Runner finalization retains attention, review-snapshot and publication checks.
  A native success cannot bypass these checks.
* Existing composers, provisional transcript entries, attachment handling and
  tab reuse are retained rather than duplicated for the Engineer.

## Verification

No Factory service, test database or user GUI is needed. Tests cover native
receipt loss, failed reads, restart/wake retries, active/question protection,
stopped accepted Engineer turns, old result rejection, FIFO admission,
publication retry fences, shared client states, pagination and existing
stateless composer/transcript interactions.

Runtime diagnostics available during this implementation contained Factory
connection retries and a project-sync conflict, but no Command ID identifying
the originally reported Engineer prompt. The code regression and mocked native
contract tests cover the reported stuck state independently of those logs.
