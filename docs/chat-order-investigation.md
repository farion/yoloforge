# Chat order: YOLO-11e4f6

Read-only inspection on 2026-12-22 used the existing authenticated Factory and
runner OpenCode APIs. No service, database, checkout or release was changed.

The chat's root command is `725b6ec8-b844-4b4f-8fb2-822f6acc0ef2`.
Its native session is `ses_factory_725b6ec8b8444b4f8fb2822f6acc0ef2`.
The native ascending message projection contains 72 rows:

| Zero-based native offset | Message |
| --- | --- |
| 0 | `msg_factory_725b6ec8b8444b4f8fb2822f6acc0ef2` |
| 17 | `msg_factory_1a7059383433433dae2a90eb10c1742f` |
| 47 | `msg_factory_10d6cc729c35448795896473b31e9c2e` |
| 53 | `msg_factory_f33dc3aed027427194fe684410273c2f` |
| 57 | `msg_factory_ca591cf3215e4c8b87a2657afdca1ae8` |
| 63 | `msg_factory_f6a9b951e4b84a11bcbddd667494778d` |

Offset 0 is the older release question; offset 47 is the later release-fix
request from the report. These offsets describe the observed API page order,
not timestamps or Factory archive sequences.

The archive window for continuation
`f6a9b951-e4b8-4a11-bcbd-dd667494778d` contains:

* sequence `491540`, sample revision 2: its current user message;
* sequences `491541`–`491554`, revisions 3–15: current assistant revisions
  and the native idle marker;
* sequence `491555`, revision 17: the root's oldest user message;
* sequences `491556`–`491570`, revision 17: that older turn's messages.

Thus a current live tail really was archived before the historical head. A
minimum transfer sequence cannot represent native conversation order.
The root's own archived final scan is complete (revision 22), while this
continuation's observed archive status is revision 17 and not complete.

## Authoritative source

The pinned OpenCode 2.4.1 `SessionStore` orders message pages by
`session_message.seq`, with a unique `(session_id, seq)` index. Its public
message JSON omits this sequence. Its opaque cursors use a message identity
which the store resolves back to that native sequence. Therefore neither the
message ID, a timestamp, nor the archive transport sequence is a substitute.

Both clients also retain minimum received display positions:
`factory-gui/src/app.rs`, `factory-gui/src/overview.rs`, and Android's
`ConversationOrdering.kt`. Any correction that supplies authoritative positions
must replace this first-arrival merge contract as well as fixing server paging.

## Implemented order contract

The authenticated archive request (`factory_archive=1`) returns original messages
and their existing native `session_message.seq` keys together. It projects through
the native session facade and serializes with the native public message schema.
Domain timestamps therefore remain epoch numbers on the wire, not ISO strings.
Each page is bounded to 16 messages plus one pagination lookahead.
It preserves the pinned native cursor encoding, so durable cursors survive updates.
Missing sessions return 404; a missing cursor source or incomplete position map
fails the page rather than silently ending the archive or scheduling repairs.
The runner validates the complete position map before persisting anything.
Its lossless outbox atomically stores content, source positions and the cursor;
retries replay that exact durable batch, without rereading OpenCode.
Factory restores the exact original metadata before fingerprinting content.

Migration 162 adds normalized native-order facts and current-content references.
Views read stored headers only, not OpenCode. History cursors identify messages,
not numerical positions; forward cursors identify updates, including position
facts referencing an unchanged content revision. Neither client takes a
minimum position or reorders native prompts by clocks.

Migration 163 retires the repair queue. There is no order-repair worker, enqueue,
retry timer or historical repair selection in normal operation or view reads.
Old runner polling endpoints remain authenticated compatibility sinks: they
return no work and accept in-flight reports without rewriting archive positions.
Native messages, tools and their parts stay intact. Factory publication facts
are placed after the native idle boundary of their own turn; native handoff tool
calls do not move.

Legacy messages without a stored source position keep their stable first archive
identity as the fallback order. This does not claim to reconstruct lost native
page boundaries. Existing source positions and content are preserved, with no
new source probing or invented native sequence. Completed archives do not poll
for position repairs in either client. Update Factory and runners together so
new captures use the source-position contract. No production migration or
deployment is performed by editing this checkout.
