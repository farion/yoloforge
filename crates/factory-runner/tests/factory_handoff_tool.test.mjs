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
    FACTORY_SAVE_INTENT_DESCRIPTION: "Save Intent",
    FACTORY_INTENT_BRIEF_DESCRIPTION: "Brief",
    FACTORY_HANDOFF_DESCRIPTION: handoffDescription,
    FACTORY_HANDOFF_ACTION: "factory_handoff",
    registerProjectKnowledge: async () => {},
    registerFactoryValues: async () => {},
    FACTORY_DIRECT_SYSTEM: directSystem,
    TextEncoder,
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
    const event = { sessionID, system: [], tools: { factory_handoff: {}, factory_propose_follow_up_intent: {}, factory_create_intent: {}, question: {} } }
    await f.hook(event)
    assert.equal("factory_handoff" in event.tools, visible)
    assert.equal("factory_create_intent" in event.tools, session.metadata?.factory_direct === true && !session.parentID)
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

test("the Direct tool proposes an Intent without closing the session or submitting anything", async () => {
  let request
  const f = await fixture({ metadata: { factory_direct: true } }, async input => { request = input })
  const name = "factory_propose_follow_up_intent"
  const event = { sessionID: "ses_direct", system: [], tools: { factory_handoff: {}, [name]: {}, question: {} } }
  await f.hook(event)
  assert.equal("factory_handoff" in event.tools, false)
  assert.equal(name in event.tools, true)
  assert.equal("question" in event.tools, false)
  assert.equal(event.system[0].text, directSystem)
  const tool = f.tools.get(name)
  assert.deepEqual(Object.keys(tool.input.properties), ["title", "prompt"])
  const result = await tool.execute({ title: "Follow up", prompt: " Write docs. " }, {
    sessionID: event.sessionID, agent: "build", messageID: "msg_direct", id: "call_direct",
  })
  assert.deepEqual(JSON.parse(JSON.stringify(request.metadata)), {
    direct_intent: { title: "Follow up", prompt: "Write docs.", enqueue: false },
  })
  assert.match(result.content, /No Intent has been created yet/u)
  assert.match(result.content, /can receive more prompts/u)

  const other = await fixture(implementation)
  const otherEvent = { sessionID, system: [], tools: { [name]: {} } }
  await other.hook(otherEvent)
  assert.equal(name in otherEvent.tools, false)
  assert.equal(otherEvent.system.length, 0)
})

test("explicit chat creation preserves enqueue versus saved draft and waits for confirmation", async () => {
  for (const enqueue of [false, true]) {
    let request
    let confirm
    const confirmation = new Promise(resolve => { confirm = resolve })
    const f = await fixture({ metadata: { factory_direct: true } }, async input => {
      request = input
      await confirmation
    })
    const tool = f.tools.get("factory_create_intent")
    assert.deepEqual(Array.from(tool.input.required), ["title", "prompt", "enqueue"])
    let finished = false
    const result = tool.execute({ title: " Intent ", prompt: " Brief ", enqueue }, {
      sessionID: "ses_direct", agent: "build", messageID: "msg_create", id: "call_create",
    }).then(value => { finished = true; return value })
    await new Promise(resolve => setImmediate(resolve))
    assert.equal(finished, false, "never report success before the Factory confirms saving")
    assert.equal(request.action, "factory_direct_intent")
    assert.deepEqual(JSON.parse(JSON.stringify(request.metadata)), {
      direct_intent: { title: "Intent", prompt: "Brief", enqueue },
    })
    confirm()
    const output = (await result).content
    assert.match(output, enqueue ? /saved and enqueued/u : /saved the Intent draft.*without enqueueing/u)
    assert.match(output, /linked in the chat/u)
  }
})

test("failed or rejected chat creation never claims success", async () => {
  const error = new Error("Saving failed or confirmation rejected")
  const f = await fixture({ metadata: { factory_direct: true } }, async () => { throw error })
  const tool = f.tools.get("factory_create_intent")
  const context = { sessionID: "ses_direct", agent: "build", messageID: "msg_create", id: "call_create" }
  await assert.rejects(tool.execute({ title: "Intent", prompt: "Brief", enqueue: false }, context), value => value === error)
  await assert.rejects(tool.execute({ title: "Intent", prompt: "Brief" }, context), /whether to enqueue/u)
})
