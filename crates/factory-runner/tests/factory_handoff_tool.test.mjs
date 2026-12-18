import assert from "node:assert/strict"
import { readFile } from "node:fs/promises"
import test from "node:test"
import vm from "node:vm"

const source = await readFile(new URL("../src/direct_intent_tool.js", import.meta.url), "utf8")
const handoffDescription = await readFile(new URL("../../../prompts/shared/factory-handoff-tool.md", import.meta.url), "utf8")
const directSystem = await readFile(new URL("../../../prompts/shared/direct-system.md", import.meta.url), "utf8")
const root = "00000000-0000-4000-8000-000000000001"
const sessionID = `ses_factory_${root.replaceAll("-", "")}`

async function fixture(session, permission = async () => {}, pluginSource = source) {
  const tools = new Map()
  let hook
  const context = {
    Plugin: { define: value => value },
    FACTORY_HANDOFF_DESCRIPTION: handoffDescription,
    FACTORY_HANDOFF_ACTION: "factory_handoff",
    registerProjectKnowledge: async () => {},
    registerFactoryValues: async () => {},
    FACTORY_DIRECT_SYSTEM: directSystem,
  }
  vm.runInNewContext(pluginSource.replace(/^import [^\r\n]*\r?\n/gmu, "")
    .replace("export default Plugin.define", "globalThis.plugin = Plugin.define"), context)
  await context.plugin.setup({
    tool: { transform: async callback => callback({ add: tool => tools.set(tool.name, tool) }) },
    session: { get: async () => session, hook: async (_name, callback) => { hook = callback } },
    permission: { assert: permission },
  })
  return { tools, hook, call: () => tools.get("factory_handoff").execute({}, {
    sessionID, agent: "build", messageID: "msg_current", id: "call_current",
  }) }
}

const implementation = {
  id: sessionID,
  metadata: { factory_command: root },
  permissions: [{ action: "factory_handoff", resource: "*", effect: "ask" }],
}

test("the plugin fixture supports LF and Windows CRLF checkouts", async () => {
  for (const newline of ["\n", "\r\n"]) {
    const f = await fixture(implementation, async () => {}, source.replace(/\r?\n/gu, newline))
    assert.match((await f.call()).content, /saved the handoff request/u)
  }
})

test("handoff is visible only in an explicitly pinned top-level implementation", async () => {
  for (const [session, visible] of [
    [implementation, true],
    [{ metadata: {} }, false],
    [{ ...implementation, parentID: "parent" }, false],
    [{ ...implementation, id: "forked_session" }, false],
    [{ ...implementation, metadata: { factory_command: "root", factory_direct: true } }, false],
    [{ ...implementation, permissions: [{ action: "*", resource: "*", effect: "allow" }] }, false],
    [{ ...implementation, permissions: [{ action: "factory_handoff", resource: "*", effect: "allow" }] }, false],
  ]) {
    const f = await fixture(session)
    const event = { sessionID, system: [], tools: Object.fromEntries([...f.tools, ["question", {}]]) }
    await f.hook(event)
    assert.equal("factory_handoff" in event.tools, visible)
    assert.equal("factory_create_intent" in event.tools, false)
    if (!visible) await assert.rejects(f.call, /only available/u)
  }
})

test("the tool sends only its own call identity, without credentials or arbitrary targets", async () => {
  let request
  const f = await fixture(implementation, async input => { request = input })
  const tool = f.tools.get("factory_handoff")
  assert.equal(tool.input.additionalProperties, false)
  assert.equal(Object.keys(tool.input.properties).length, 0)
  const result = await f.call()
  assert.equal(request.sessionID, sessionID)
  assert.equal(request.action, "factory_handoff")
  assert.deepEqual(JSON.parse(JSON.stringify(request.resources)), ["call_current"])
  assert.deepEqual(JSON.parse(JSON.stringify(request.metadata)), { factory_handoff: {} })
  assert.deepEqual(JSON.parse(JSON.stringify(request.save)), [])
  assert.match(result.content, /saved the handoff request/u)
  assert.match(result.content, /end the turn/u)
  assert.match(result.content, /Nothing has been merged, released or deployed/u)
})

test("native permission errors propagate unchanged instead of claiming handoff", async () => {
  const reason = new Error("Handle newer input first, then retry")
  const f = await fixture(implementation, async () => { throw reason })
  await assert.rejects(f.call, error => error === reason)
})

test("Direct suggestions use the answer link without a proposal tool or permission request", async () => {
  let requests = 0
  const f = await fixture({ metadata: { factory_direct: true } }, async () => { requests++ })
  const name = "factory_propose_follow_up_intent"
  assert.equal(f.tools.has(name), false)
  const event = { sessionID: "ses_direct", system: [], tools: Object.fromEntries([...f.tools, ["question", {}]]) }
  await f.hook(event)
  assert.equal("factory_handoff" in event.tools, false)
  assert.equal("factory_create_intent" in event.tools, false)
  assert.equal("question" in event.tools, false)
  assert.equal(event.system[0].text, directSystem)
  assert.ok(directSystem.includes("[Folge-Intent erstellen](yoloforge://direct/follow-up)"))
  assert.equal(directSystem.includes(name), false)
  assert.match(directSystem, /no proposal tool or separate drafting run/u)
  assert.equal(requests, 0)

  const other = await fixture(implementation)
  assert.equal(other.tools.has(name), false)
  const otherEvent = { sessionID, system: [], tools: Object.fromEntries(other.tools) }
  await other.hook(otherEvent)
  assert.equal("factory_create_intent" in otherEvent.tools, false)
  assert.equal(otherEvent.system.length, 0)
})

test("Intent and draft requests use only the editable follow-up form, never the inline tool", async () => {
  for (const session of [
    { metadata: { factory_direct: true } },
    { metadata: { factory_direct: true }, parentID: "parent" },
    implementation,
    { metadata: {} },
  ]) {
    const f = await fixture(session)
    assert.equal(f.tools.has("factory_create_intent"), false)
  }
  assert.equal(directSystem.includes("factory_create_intent"), false)
  assert.match(directSystem, /user asks to create an Intent or Intent draft/u)
  assert.match(directSystem, /Use only the follow-up link, never an inline confirmation dialog/u)
  assert.match(directSystem, /saved without enqueueing/u)
  assert.match(directSystem, /links only open editable forms/u)
  assert.match(directSystem, /Do not claim that an Intent or release was created/u)
})
