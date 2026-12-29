import { test } from "node:test"
import assert from "node:assert/strict"
import { registerTurnSignal, validTurnSignal, turnSignalGuidance } from "../src/turn_signal.js"

test("strict structured classification, independent of answer wording", () => {
  for (const status of ["idle", "needs_input", "completed"])
    assert.ok(validTurnSignal({ status, reason: "Short reason" }))
  assert.ok(validTurnSignal({status:"idle",reason:"🟢".repeat(240)}))
  for (const value of [null, {}, {status:"unknown",reason:"ok"}, {status:"idle",reason:" "},
    {status:"idle",reason:"x".repeat(241)}, {status:"idle",reason:"ok",answer:"?"}])
    assert.ok(!validTurnSignal(value))
  assert.match(turnSignalGuidance, /offered action.*Intent or Release/u)
  assert.match(turnSignalGuidance, /never append metadata/u)
  assert.match(turnSignalGuidance, /Use needs_input by default/u)
  assert.match(turnSignalGuidance, /archive decision/u)
  assert.match(turnSignalGuidance, /entire request is genuinely finished/u)
  assert.match(turnSignalGuidance, /not chat completion/u)
  assert.match(turnSignalGuidance, /idle is a legacy non-completion signal/u)
})

test("signal is durable session metadata, not appended answer text; updates replace previous signal", async () => {
  let tool, hook
  let session = {metadata:{factory_command:"owner"}}
  const ctx = {
    tool:{transform:async f => f({add:definition => {tool = definition}})},
    session:{
      hook:async (name, f) => {assert.equal(name,"context");hook=f},
      get:async () => session,
      update:async input => {session = {metadata:input.metadata}},
    },
  }
  await registerTurnSignal(ctx)
  const event = {system:[],messages:[{text:"Complete original answer?"}]}
  hook(event)
  assert.equal(event.messages[0].text,"Complete original answer?")
  for (const status of ["needs_input","idle","completed","needs_input"]) {
    await tool.execute({status,reason:"User decision"},{sessionID:"s",messageID:"reply"})
    assert.deepEqual(session.metadata,{factory_command:"owner",
      factory_turn_signal:{status,reason:"User decision",message_id:"reply"}})
  }
  await assert.rejects(tool.execute({status:"idle",reason:" "},{sessionID:"s",messageID:"reply"}))
  assert.equal(session.metadata.factory_turn_signal.status,"needs_input")
})
