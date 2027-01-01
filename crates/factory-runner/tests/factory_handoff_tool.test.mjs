import assert from "node:assert/strict"
import { readFile } from "node:fs/promises"
import test from "node:test"
import vm from "node:vm"

const source = await readFile(new URL("../src/direct_intent_tool.js", import.meta.url), "utf8")
const handoffDescription = await readFile(new URL("../../../prompts/shared/factory-handoff-tool.md", import.meta.url), "utf8")
const directSystem = await readFile(new URL("../../../prompts/shared/direct-system.md", import.meta.url), "utf8")
const factoryContext = await readFile(new URL("../../../prompts/shared/factory-context.md", import.meta.url), "utf8")
const knowledgeSource = await readFile(new URL("../../factory-opencode/src/project_knowledge_tool.js", import.meta.url), "utf8")
const { registerFactoryContext, registerFactoryValues } = await import(`data:text/javascript;base64,${Buffer.from(knowledgeSource).toString("base64")}`)
const buildGuidance = await readFile(new URL("../../../prompts/shared/no-intents-chat.md", import.meta.url), "utf8")
const root = "00000000-0000-4000-8000-000000000001"
const sessionID = `ses_factory_${root.replaceAll("-", "")}`

async function fixture(session, permission = async () => {}, pluginSource = source, noIntents = false, valuesOptions) {
  const tools = new Map()
  const hooks = []
  const context = {
    Plugin: { define: value => value },
    FACTORY_HANDOFF_DESCRIPTION: handoffDescription,
    FACTORY_HANDOFF_ACTION: "factory_handoff",
    registerProjectKnowledge: async () => {},
    registerFactoryValues: valuesOptions ? ctx => registerFactoryValues(ctx, valuesOptions) : async () => {},
    registerFactoryContext,
    FACTORY_CONTEXT_SYSTEM: factoryContext,
    FACTORY_DIRECT_SYSTEM: directSystem,
    FACTORY_CHAT_BUILD_GUIDANCE: noIntents ? buildGuidance : "",
  }
  vm.runInNewContext(pluginSource.replace(/^import [^\r\n]*\r?\n/gmu, "")
    .replace("export default Plugin.define", "globalThis.plugin = Plugin.define"), context)
  await context.plugin.setup({
    tool: { transform: async callback => callback({ add: tool => tools.set(tool.name, tool) }) },
    session: { get: async () => session, hook: async (_name, callback) => { hooks.push(callback) } },
    permission: { assert: permission },
  })
  return { tools, hook: async event => { for (const hook of hooks) await hook(event) },
    call: () => tools.get("factory_handoff").execute({}, {
    sessionID, agent: "build", messageID: "msg_current", id: "call_current",
  }) }
}

const implementation = {
  id: sessionID,
  metadata: { factory_command: root },
  permissions: [{ action: "factory_handoff", resource: "*", effect: "ask" }],
}

test("Chats and every Intent role receive common orientation without acquiring Chat policy or tools", async () => {
  for (const role of ["chat", "implementer", "reviewer", "discussion", "merger", "memorizer", "supervisor"]) {
    const chat = role === "chat"
    const session = { id: sessionID, metadata: { factory_command: root, factory_direct: chat } }
    const f = await fixture(session)
    const event = { sessionID, system: [{ type: "text", text: `${role} policy` }],
      tools: { read: {}, factory_handoff: {}, question: {} } }
    await f.hook(event)
    assert.equal(event.system[0].text, `${role} policy`)
    assert.equal(event.system.filter(block => block.text === factoryContext).length, 1)
    assert.equal(event.system.some(block => block.text === directSystem), chat)
    assert.equal("factory_handoff" in event.tools, false)
    assert.equal("question" in event.tools, !chat)
    assert.ok(event.tools.read)
  }
})

test("the plugin fixture supports LF and Windows CRLF checkouts", async () => {
  for (const newline of ["\n", "\r\n"]) {
    const f = await fixture(implementation, async () => {}, source.replace(/\r?\n/gu, newline))
    assert.match((await f.call()).content, /saved the handoff request/u)
  }
})

test("no-intents adds default build guidance only to Chats without removing execution tools", async () => {
  for (const noIntents of [false, true]) {
    for (const chat of [false, true]) {
      const session = chat ? { metadata: { factory_direct: true } } : implementation
      const f = await fixture(session, async () => {}, source, noIntents)
      const event = { sessionID, system: [], tools: { bash: {}, patch: {}, task: {} } }
      await f.hook(event)
      assert.equal(event.system.some(block => block.text === buildGuidance), chat && noIntents)
      assert.deepEqual(Object.keys(event.tools), ["bash", "patch", "task"])
    }
  }
  assert.match(buildGuidance, /explicitly requests builds or tests/u)
  assert.match(buildGuidance, /make requested changes to validation/u)
  assert.match(buildGuidance, /do not propose an Intent for those edits/u)
  assert.match(directSystem, /Exception:.*validation.*release/u)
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

test("implementation go-aheads and ready proposals offer Intents on every Runner", async () => {
  for (const noIntents of [false, true]) {
    const f = await fixture({ metadata: { factory_direct: true } }, async () => {}, source, noIntents)
    const event = { sessionID, system: [], tools: { patch: {} } }
    await f.hook(event)
    const instructions = event.system.map(block => block.text).join("\n\n")
    assert.match(instructions, /do not limit this suggestion to substantial or complex tasks/u)
    for (const wording of ["mach", "mach das", "umsetzen", "umsetzten", "implementiere das"]) {
      assert.ok(instructions.includes(`"${wording}"`))
    }
    assert.match(instructions, /implementation-ready proposal with a concrete goal and enough requirements/u)
    assert.match(instructions, /Do not wait for the user to say "Intent" or confirm/u)
    assert.match(instructions, /mark unapproved proposals as proposals in the brief/u)
    assert.match(instructions, /instead of silently starting implementation or asking another confirmation question/u)
    assert.match(instructions, /A general go-ahead is not by itself a request to implement here/u)
    assert.match(instructions, /do not override the direct-execution exceptions below or an explicit request to work here/u)
    assert.match(instructions, /authorization alone does not specify that implementation must happen in this Chat/u)
    assert.match(instructions, /\[Folge-Intent erstellen\]\(yoloforge:\/\/direct\/follow-up\)/u)
  }
})

test("substantial work and Blender remain allowed after declining an Intent on every Runner", async () => {
  for (const noIntents of [false, true]) {
    const f = await fixture({ metadata: { factory_direct: true } }, async () => {}, source, noIntents)
    const event = { sessionID, system: [], tools: { blender: {}, patch: {} } }
    await f.hook(event)
    const instructions = event.system.map(block => block.text).join("\n\n")
    assert.match(instructions, /including Blender to build 3D models/u)
    assert.match(instructions, /suggest a follow-up Intent as an option, not a requirement/u)
    assert.match(instructions, /If the user declines the Intent or asks to do the work here, carry out/u)
    assert.match(instructions, /even when it is substantial/u)
    assert.doesNotMatch(instructions, /Do not start substantial code changes|even if explicitly asked/u)
    assert.deepEqual(Object.keys(event.tools), ["blender", "patch"])
    if (noIntents) assert.match(instructions, /including necessary builds and tests/u)
  }
})

test("GitHub build repair guidance applies to Chats on both execution and no-intents Runners", async () => {
  for (const noIntents of [false, true]) {
    const f = await fixture({ metadata: { factory_direct: true } }, async () => {}, source, noIntents)
    const event = { sessionID, system: [], tools: { bash: {}, patch: {} } }
    await f.hook(event)
    const instructions = event.system.map(block => block.text).join("\n\n")
    assert.match(instructions, /repair failed GitHub Actions \/ CI builds/u)
    assert.match(instructions, /application-code changes/u)
    assert.match(instructions, /every Runner, including normal Intent-capable Runners/u)
    assert.match(instructions, /do not propose an Intent merely because a GitHub build needs repair/u)
    assert.match(instructions, /run the relevant local build\/tests as needed/u)
    assert.match(instructions, /does not by itself authorize Git commits, pushes, releases or deployment/u)
    assert.match(instructions, /Do not rerun workflows that publish or deploy without explicit user authorization/u)
    assert.equal(event.system.some(block => block.text === buildGuidance), noIntents)
  }
})

test("explicit user requests override Chat autonomy defaults on every Runner, not tool grants", async () => {
  for (const noIntents of [false, true]) {
    const f = await fixture({ metadata: { factory_direct: true } }, async () => {}, source, noIntents)
    const event = { sessionID, system: [], tools: { bash: {}, patch: {} } }
    await f.hook(event)
    const instructions = event.system.map(block => block.text).join("\n\n")
    assert.match(instructions, /Explicit user authorization takes precedence over this Chat's behavioral defaults and autonomy restrictions/u)
    assert.match(instructions, /restrictions prevent actions you choose on your own/u)
    assert.match(instructions, /local or remote commands, Ansible runs, service installation or startup, builds, tests, Git operations, releases, artifact publication and deployments/u)
    assert.match(instructions, /LiteLLM on a named host authorizes that LiteLLM run, not deploying YoloForge or changing unrelated services/u)
    assert.match(instructions, /Do not refuse or request the same authorization again/u)
    assert.match(instructions, /tool permissions, resource grants, mandatory approval gates and higher-priority safety and security rules remain binding/u)
    assert.match(instructions, /do not bypass them or treat user authorization as a resource grant/u)
    assert.doesNotMatch(instructions, /Never execute a release in a Direct|prohibition on release execution and deployment/u)
    assert.deepEqual(Object.keys(event.tools), ["bash", "patch"])
    if (noIntents) {
      assert.match(instructions, /same explicit user authorization rule as in other Chats applies to every action/u)
      assert.match(instructions, /not actions you decide to add yourself/u)
    }
  }
})

test("requested execution stays direct while release forms and unrequested side effects remain separate", () => {
  assert.match(directSystem, /Editing a release\/deployment script alone does not authorize running it; an explicit request to execute it does/u)
  assert.match(directSystem, /Do not autonomously run release scripts/u)
  assert.match(directSystem, /When the user explicitly requests release execution or deployment, perform that requested work directly/u)
  assert.match(directSystem, /applies to YoloForge and to other projects or services alike/u)
  assert.match(directSystem, /Do not substitute a release form or an Intent for explicitly requested execution/u)
  assert.match(directSystem, /When the user asks for the Factory release form, your completed answer says that changes still need rollout/u)
  assert.match(directSystem, /\[Release vorbereiten\]\(yoloforge:\/\/direct\/release\)/u)
  assert.match(directSystem, /Use a different directory, branch or worktree when the user explicitly requests it/u)
  assert.match(directSystem, /unless the user explicitly requests that specific destructive operation/u)
  assert.match(buildGuidance, /carry those out only if the user explicitly requests them as well/u)
})

test("release repairs offer the existing retry workflow on every Chat Runner without starting it", async () => {
  for (const noIntents of [false, true]) {
    const f = await fixture({ metadata: { factory_direct: true } }, async () => {}, source, noIntents)
    const event = { sessionID, system: [], tools: { bash: {}, patch: {} } }
    await f.hook(event)
    const instructions = event.system.map(block => block.text).join("\n\n")
    assert.match(instructions, /or this Chat has fixed a release failure, offer the existing editable release form/u)
    assert.match(instructions, /explicitly offer to retry the affected release through the existing Factory release workflow/u)
    assert.match(instructions, /even when the repair only changed scripts or configuration and no application rollout is pending/u)
    assert.match(instructions, /A repair request alone does not authorize retrying the release/u)
    assert.match(instructions, /do not start a retry automatically or replace this offer with a follow-up Intent/u)
    assert.match(instructions, /State that the release has not been retried unless it actually has/u)
    assert.match(instructions, /do not offer another retry if an explicitly authorized retry already succeeded/u)
    assert.match(instructions, /\[Release vorbereiten\]\(yoloforge:\/\/direct\/release\)/u)
    assert.match(instructions, /These links only open editable forms/u)
    assert.deepEqual(Object.keys(event.tools), ["bash", "patch"])
  }
})

test("requested Git and PR merges stay in Chats on every Runner with required checks", async () => {
  for (const noIntents of [false, true]) {
    const f = await fixture({ metadata: { factory_direct: true } }, async () => {}, source, noIntents)
    const event = { sessionID, system: [], tools: { bash: {}, patch: {} } }
    await f.hook(event)
    const instructions = event.system.map(block => block.text).join("\n\n")
    assert.match(instructions, /perform requested commits, pushes, PR integration and merges directly in this Chat/u)
    assert.match(instructions, /Do not propose or require an Intent for this work/u)
    assert.match(instructions, /integration and conflict resolution, related code\/test fixes/u)
    assert.match(instructions, /takes precedence over the Intent recommendation and the --no-intents default/u)
    assert.match(instructions, /commit preflight before each push/u)
    assert.match(instructions, /Never run Git commands unless the user explicitly requests/u)
    assert.match(instructions, /does not authorize unrelated changes, force pushes, releases or deployment/u)
    assert.match(instructions, /do not reset, clean or overwrite/u)
    assert.equal("factory_handoff" in event.tools, false)
    assert.deepEqual(Object.keys(event.tools), ["bash", "patch"])
  }
  assert.match(buildGuidance, /Git \/ pull-request work stays in this Chat/u)
  assert.match(buildGuidance, /Do not propose or require an Intent for this work/u)
  assert.match(buildGuidance, /Git request authorizes these necessary checks without a separate build\/test request/u)
})

test("Chat context preserves the native agent and appends only the configured prompts", async () => {
  for (const agent of ["build", "plan"]) {
    const session = { id: sessionID, agent, metadata: { factory_command: root, factory_direct: true } }
    const f = await fixture(session)
    const event = { sessionID, agent, system: [{ type: "text", text: "native policy" }], tools: {} }
    await f.hook(event)
    assert.equal(session.agent, agent)
    assert.equal(event.agent, agent)
    assert.deepEqual(event.system.map(block => block.text), ["native policy", factoryContext, directSystem])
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
  assert.match(directSystem, /kein Tool, keinen separaten\s+Entwurfslauf/u)
  assert.equal(requests, 0)

  const other = await fixture(implementation)
  assert.equal(other.tools.has(name), false)
  const otherEvent = { sessionID, system: [], tools: Object.fromEntries(other.tools) }
  await other.hook(otherEvent)
  assert.equal("factory_create_intent" in otherEvent.tools, false)
  assert.deepEqual(otherEvent.system.map(block => block.text), [factoryContext])
})

test("explicit Intent creation uses scoped administration; suggestions and requested forms use links", async () => {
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
  assert.match(directSystem, /Bei ausdrücklichem Auftrag zur Anlage, Speicherung oder Einreihung von Intents\s+im aktuellen Projekt nutze `factory_admin_context` und `factory_admin_manage`\s+mit `create_intent`/u)
  assert.match(directSystem, /Ein Sammelauftrag genügt/u)
  assert.match(directSystem, /Lege Voraussetzungen zuerst an und verwende die\s+zurückgegebenen IDs in `depends_on`/u)
  assert.match(directSystem, /Wiederhole Zustellungen nur mit identischem\s+Inhalt und derselben request_id/u)
  assert.match(directSystem, /`set_dependencies` mit der aktuellen Revision und vollständigen Liste aus\s+`factory_admin_context\(intent\)`/u)
  assert.match(directSystem, /Ein Vorschlag oder allgemeines Umsetzungs-Go ist kein solcher Auftrag/u)
  const formPolicy = directSystem.slice(directSystem.indexOf("Für bloße Vorschläge"))
  assert.match(formPolicy, /^Für bloße Vorschläge und ausdrücklich gewünschte bearbeitbare Formulare/u)
  assert.match(formPolicy, /Nutze nur den Folge-Intent-Link/u)
  assert.match(formPolicy, /keinen Inline-Bestätigungsdialog/u)
  assert.match(formPolicy, /links only open editable forms/u)
  assert.match(formPolicy, /Do not claim that an Intent or release was created/u)
})

test("Chat plugin retains scoped Intent creation and forwards the exact request without a handoff", async () => {
  for (const noIntents of [false, true]) {
    const calls = []
    let status = 403
    const f = await fixture({
      id: sessionID, metadata: { factory_command: root, factory_direct: true },
    }, async () => { assert.fail("Intent creation must not request an implementation handoff") }, source, noIntents, {
      grantFor: id => id === sessionID ? {
        analysis: true, token: "scoped-token",
        endpoint: "https://factory.example/values-runtime/runner/command",
      } : undefined,
      request: (url, options) => {
        calls.push({ url, options })
        return Response.json(status === 403
          ? { code: "unauthorized", message: "Intent creation denied by current grant" }
          : { request_id: root, result: { state: "draft" } }, { status })
      },
    })
    const event = { sessionID, system: [], tools: Object.fromEntries(f.tools) }
    await f.hook(event)
    assert.ok(event.tools.factory_admin_context)
    assert.ok(event.tools.factory_admin_manage)
    assert.equal("factory_create_intent" in event.tools, false)
    assert.equal("factory_handoff" in event.tools, false)
    assert.equal(calls.length, 0, "Opening Chat context must not create an Intent")
    const input = { request: { reason: "Explicitly requested draft", operation: {
      action: "create_intent", body: { request_id: root, title: "Regression", depends_on: [] },
    } } }
    const run = () => event.tools.factory_admin_manage.execute(input, { sessionID })
    assert.equal(JSON.parse((await run()).content).status, 403)
    assert.equal(calls.length, 1, "Denied writes must not retry automatically")
    status = 200
    assert.equal(JSON.parse((await run()).content).result.state, "draft")
    assert.equal(calls.length, 2)
    assert.equal(calls[0].options.body, calls[1].options.body)
    assert.equal(calls[1].url, "https://factory.example/chat-runtime/runner/command")
    assert.deepEqual(JSON.parse(calls[1].options.body), { action: "intent_write", ...input })
    const child = { sessionID: "child", system: [], tools: Object.fromEntries(f.tools) }
    await f.hook(child)
    assert.equal("factory_admin_manage" in child.tools, false)
    await f.tools.get("factory_admin_manage").execute(input, { sessionID: "child" })
    assert.equal(calls.length, 2, "Non-root sessions cannot submit an Intent")
  }
})

test("follow-up briefs contain the conversation requirements, not draft form instructions", () => {
  assert.match(directSystem, /keine Chatantwort\s+und kein Gesprächsprotokoll/u)
  assert.match(directSystem, /aus dem gesamten relevanten Gespräch/u)
  assert.match(directSystem, /Spätere Korrekturen und Entscheidungen gelten; verworfene Vorschläge\s+entfallen/u)
  assert.match(directSystem, /Eigene Vorschläge sind nur nach Zustimmung verbindlich/u)
  assert.match(directSystem, /Erfinde keine Anforderungen\s+oder technischen Tatsachen/u)
  assert.match(directSystem, /nicht automatisch den Chat/u)
  assert.match(directSystem, /alle umsetzungsrelevanten Informationen ausdrücklich/u)
  assert.match(directSystem, /ersetze Gesprächsverweise durch konkrete Beschreibungen/u)
  assert.match(directSystem, /überprüfbare Akzeptanzkriterien/u)
  assert.match(directSystem, /ohne\s+notwendigen Kontext oder relevante Beispiele wegzulassen/u)
  assert.match(directSystem, /beliebig viele Folge-Intents pro Antwort und in weiteren Antworten/u)
  assert.match(directSystem, /für jeden einen eigenen Block mit Titel, vollständigem\s+Auftrag und eigenem Aktionslink/u)
  assert.match(directSystem, /Alles vor dem Aktionslink wird zum Intenttext: ausschließlich fachlicher\s+und technischer Auftragsinhalt/u)
  assert.match(directSystem, /keine Gesprächseinleitung oder Hinweise\s+zur Formularbedienung/u)
  assert.match(directSystem, /Entwurf oder Einreihen wird ausschließlich im\s+Formular entschieden/u)
  assert.match(directSystem, /allein mit diesem Text und Projektzugriff/u)
  assert.match(directSystem, /Gewöhnliche Antworten erhalten keinen Aktionslink/u)
  assert.doesNotMatch(directSystem, /For a requested draft, state that it should be saved without enqueueing/u)
})
