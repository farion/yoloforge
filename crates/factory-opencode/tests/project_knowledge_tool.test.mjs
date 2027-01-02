import assert from "node:assert/strict"
import { readFile } from "node:fs/promises"
import test from "node:test"

const source = await readFile(new URL("../src/project_knowledge_tool.js", import.meta.url), "utf8")
const { registerFactoryContext, registerProjectKnowledge, registerFactoryValues, registerChatAnalysisTools } = await import(`data:text/javascript;base64,${Buffer.from(source).toString("base64")}`)
const name = "factory_project_knowledge"
const command = "00000000-0000-4000-8000-000000000001"
const root = `ses_factory_${command.replaceAll("-", "")}`

test("Factory orientation is system context only for managed sessions and their descendants", async () => {
  const instructions = await readFile(new URL("../../../prompts/shared/factory-context.md", import.meta.url), "utf8")
  const sessions = new Map([
    [root, { id: root, metadata: { factory_command: command } }],
    ["child", { id: "child", parentID: root }],
    ["grandchild", { id: "grandchild", parentID: "child" }],
    ["foreign", { id: "foreign", metadata: { factory_command: command } }],
    ["cycle", { id: "cycle", parentID: "cycle" }],
  ])
  let hook
  await registerFactoryContext({
    session: {
      get: ({ sessionID }) => sessions.get(sessionID),
      hook: (name, callback) => { assert.equal(name, "context"); hook = callback },
    },
  }, instructions)
  for (const sessionID of [root, "child", "grandchild", "foreign", "cycle", "missing", undefined]) {
    const event = { sessionID, system: [{ type: "text", text: "Role-specific restrictions" }],
      tools: { read: {}, factory_project_knowledge: {} }, messages: [{ text: "Original user input" }] }
    const before = structuredClone(event)
    await hook(event)
    const managed = [root, "child", "grandchild"].includes(sessionID)
    assert.deepEqual(event.system, [...before.system, ...(managed ? [{ type: "text", text: instructions }] : [])])
    assert.deepEqual(event.tools, before.tools)
    assert.deepEqual(event.messages, before.messages)
  }
})

test("shared orientation preserves scope, explicit handoffs and role restrictions without claiming shared memory", async () => {
  const instructions = await readFile(new URL("../../../prompts/shared/factory-context.md", import.meta.url), "utf8")
  assert.ok(instructions.split(/\s+/u).length <= 350)
  for (const requirement of [
    /Factory coordinates Intents, agents, review and integration/u,
    /Chat is a direct conversation, not an automatic Intent/u,
    /grants no additional tools, permissions or authority/u,
    /Preserve their changes/u,
    /do not automatically share conversation history/u,
    /factory_project_knowledge when available and permitted/u,
    /handoff must be understandable without your conversation/u,
    /without confirmation/u,
    /Distinguish stored state, your own observations and assumptions/u,
    /Missing access does not mean/u,
    /targeted lookups/u,
    /Respect read-only, tool and output restrictions/u,
    /never requires unavailable tools or an MCP connection/u,
    /concrete error, attempted remedies and required next step/u,
    /only through the interaction mechanism allowed for your role/u,
  ]) assert.match(instructions, requirement)
})

async function fixture({ enabled = true, status = 200, content = "[]" } = {}) {
  const sessions = new Map([
    [root, { id: root, metadata: { factory_command: command } }],
    ["child", { id: "child", parentID: root }],
    ["grandchild", { id: "grandchild", parentID: "child" }],
    ["foreign", { id: "foreign", metadata: { factory_command: command } }],
    ["cycle", { id: "cycle", parentID: "cycle" }],
  ])
  let tool, hook
  const requests = []
  await registerProjectKnowledge({
    tool: { transform: callback => callback({ add: entry => { tool = entry } }) },
    session: { get: ({ sessionID }) => sessions.get(sessionID), hook: (_, callback) => { hook = callback } },
  }, {
    grantFor: id => id === root && enabled ? { token: "opaque", endpoint: "https://factory.example/read" } : undefined,
    request: (url, options) => {
      requests.push({ url, options })
      return new Response(content, { status })
    },
  })
  return { requests, input: tool.input, async visible(sessionID) {
    const tools = { [name]: tool, other: {} }
    await hook({ tools, sessionID })
    assert.ok(tools.other)
    return name in tools
  }, execute: (sessionID, input = { query: "tests" }) => tool.execute(input, { sessionID }) }
}

test("project knowledge uses a provider-compatible object schema without top-level unions", async () => {
  const f = await fixture()
  assert.equal(f.input.type, "object")
  for (const keyword of ["oneOf", "anyOf", "allOf", "enum", "const", "not"]) {
    assert.equal(Object.hasOwn(f.input, keyword), false, `Tool schema must not contain top-level ${keyword}`)
  }
  assert.equal(f.input.additionalProperties, false)
  assert.deepEqual(Object.keys(f.input.properties).sort(), ["id", "query"])
  assert.equal(f.input.properties.query.maxLength, 512)
  assert.equal(f.input.properties.id.format, "uuid")
  for (const input of [{ query: "tests" }, { id: command }]) {
    assert.match((await f.execute(root, input)).content, /No matching/)
    assert.deepEqual(JSON.parse(f.requests.at(-1).options.body), input)
  }
})

test("project knowledge enforces exactly one selector before making a request", async () => {
  const f = await fixture()
  for (const sessionID of [root, "child", "grandchild"]) {
    for (const input of [{}, { query: "tests", id: command }]) {
      assert.match((await f.execute(sessionID, input)).content, /Supply either a query.*or a valid note ID/)
    }
  }
  assert.equal(f.requests.length, 0)
  assert.match((await f.execute("foreign", {})).content, /not available/)
})

test("only managed root sessions and their descendants can use the tool", async () => {
  const f = await fixture()
  for (const id of [root, "child", "grandchild"]) assert.equal(await f.visible(id), true)
  for (const id of ["foreign", "cycle", "missing"]) {
    assert.equal(await f.visible(id), false)
    assert.match((await f.execute(id)).content, /not available/)
  }
  assert.equal(f.requests.length, 0)
  assert.match((await f.execute("grandchild", { id: command })).content, /No matching/)
  assert.equal(f.requests[0].options.headers.authorization, "Bearer opaque")
  assert.deepEqual(JSON.parse(f.requests[0].options.body), { id: command })
})

test("opt-out hides and rejects the tool; upstream errors differ from empty results", async () => {
  const disabled = await fixture({ enabled: false })
  assert.equal(await disabled.visible("child"), false)
  assert.match((await disabled.execute(root)).content, /not available/)
  assert.equal(disabled.requests.length, 0)
  for (const options of [{ status: 500 }, { content: "invalid JSON" }, { content: "🌿".repeat(2049) }]) {
    assert.match((await (await fixture(options)).execute(root)).content, /HTTP (500|200)/)
  }
})

const list = "factory_list_values", read = "factory_read_value", publish = "factory_publish_github_release"
const runners = "factory_list_runners", logs = "factory_runner_logs"

async function valuesFixture({ publishAllowed = false, analysisAllowed = false, response = () => Response.json({ entries: [] }) } = {}) {
  const tools = {}, calls = []
  const hooks = []
  await registerFactoryValues({
    tool: { transform: callback => callback({ add: entry => { tools[entry.name] = entry } }) },
    session: {
      get: ({ sessionID }) => sessionID === "child" ? { id: "child", parentID: root } : { id: sessionID, metadata: { factory_command: command } },
      hook: (_, callback) => { hooks.push(callback) },
    },
  }, {
    grantFor: id => id === root ? { token: "opaque", endpoint: "https://factory.example/values-runtime/runner/command",
      publish: publishAllowed, analysis: analysisAllowed } : undefined,
    request: (url, options) => { calls.push({ url, options }); return response() },
  })
  return { calls, async visible(sessionID) {
    const visible = { ...tools }
    for (const hook of hooks) await hook({ sessionID, tools: visible })
    return Object.keys(visible)
  }, run: (tool, sessionID, input = {}) => tools[tool].execute(input, { sessionID }) }
}

test("Chat tools are root-only and explicitly listed; visibility does not grant administrative authority", async () => {
  const tools = {}, hooks = [], calls = []
  let enabled = false, status = 200
  await registerChatAnalysisTools({
    tool: { transform: callback => callback({ add: entry => { tools[entry.name] = entry } }) },
    session: {
      get: ({ sessionID }) => sessionID === "child" ? { id: "child", parentID: root } : { id: sessionID, metadata: { factory_command: command } },
      hook: (_, callback) => { hooks.push(callback) },
    },
  }, {
    grantFor: () => ({ analysis: enabled, engineer: true, token: "opaque", endpoint: "https://factory.example/values-runtime/actor/command" }),
    request: (url, options) => { calls.push({ url, options }); return Response.json({ accepted: true }, { status }) },
  })
  const visible = async sessionID => {
    const result = { ...tools, unrelated: {} }
    for (const hook of hooks) await hook({ sessionID, tools: result })
    return Object.keys(result)
  }
  assert.deepEqual(await visible(root), ["factory_project_log", "factory_server_logs", "unrelated"])
  enabled = true
  assert.equal((await visible(root)).length, 15)
  const { readFile } = await import("node:fs/promises")
  const protocol = await readFile(new URL("../../factory-protocol/src/settings_values.rs", import.meta.url), "utf8")
  const declared = [...protocol.match(/pub const ANALYSIS_TOOLS[^=]*= &\[([\s\S]*?)\];/u)[1]
    .matchAll(/"(factory_[^"]+)"/gu)].map(match => match[1]).sort()
  const adminProtocol = await readFile(new URL("../../factory-protocol/src/chat_admin.rs", import.meta.url), "utf8")
  declared.push(...[...adminProtocol.match(/pub const TOOLS[^=]*= &\[([\s\S]*?)\];/u)[1]
    .matchAll(/"(factory_[^"]+)"/gu)].map(match => match[1]))
  assert.deepEqual(Object.keys(tools).sort(), declared.sort(), "Every registered tool needs an explicit Chat tool rule; administrative authority is checked by the server")
  for (const name of ["factory_intent_action", "factory_create_intent", "factory_prompt_session",
    "factory_interrupt_session", "factory_start_release"]) assert.equal(tools[name], undefined)
  for (const sessionID of ["child", "foreign"]) {
    assert.deepEqual(await visible(sessionID), ["unrelated"])
    assert.match((await tools.factory_read_session.execute({ root: command }, { sessionID })).content, /Not available/)
    assert.match((await tools.factory_server_logs.execute({}, { sessionID })).content, /Not available/)
  }
  assert.equal(calls.length, 0)
  assert.deepEqual(JSON.parse((await tools.factory_read_session.execute({ root: command, project: "foreign", action: "start_release" }, { sessionID: root })).content), { accepted: true })
  assert.equal(calls[0].url, "https://factory.example/chat-runtime/actor/command")
  assert.deepEqual(JSON.parse(calls[0].options.body), { action: "read_session", root: command })
  assert.equal(calls[0].options.redirect, "error")
  assert.equal(calls[0].options.headers.authorization, "Bearer opaque")
  assert.deepEqual(tools.factory_server_logs.input.required, [])
  await tools.factory_server_logs.execute({
    lines: 30, since_ms: 10, until_ms: 20, cursor: "boot:1", runner: "foreign", action: "start_release",
  }, { sessionID: root })
  assert.deepEqual(JSON.parse(calls[1].options.body), {
    action: "server_logs", lines: 30, since_ms: 10, until_ms: 20, cursor: "boot:1",
  })
  status = 409
  const result = await tools.factory_read_intent.execute({ intent: command }, { sessionID: root })
  assert.match(result.content, /HTTP 409/)
  assert.equal(calls.length, 3, "Errors do not cause hidden retries")
  enabled = false
  assert.deepEqual(await visible(root), ["factory_project_log", "factory_server_logs", "unrelated"])
  enabled = true
  await tools.factory_validation_runs.execute({ run: command }, { sessionID: root })
  assert.deepEqual(JSON.parse(calls.at(-1).options.body), { action: "validation_runs", run: command })
  assert.equal(tools.factory_validation_runs.input.properties.run.format, "uuid")
})

test("every HTTP 4xx stays an HTTP rejection across Factory tools, including malformed error bodies", async () => {
  let status = 400
  const f = await valuesFixture({
    publishAllowed: true, analysisAllowed: true,
    response: () => new Response("<html>not a JSON error</html>", { status }),
  })
  const names = [list, read, publish, runners, logs,
    "factory_server_logs", "factory_admin_context", "factory_admin_manage"]
  for (status = 400; status < 500; status++) {
    for (const name of names) {
      const { content } = await f.run(name, root)
      assert.match(content, new RegExp(`HTTP ${status}\\b`), `${name}: ${content}`)
      assert.doesNotMatch(content, /connection|unreachable|transport|timed out|may have committed/iu,
        `${name}: HTTP ${status} is not a connection failure`)
    }
    const knowledge = await fixture({ status, content: "not JSON" })
    const { content } = await knowledge.execute(root)
    assert.match(content, new RegExp(`HTTP ${status}\\b`))
    assert.doesNotMatch(content, /connection|unreachable|transport|timed out/iu)
  }
  assert.equal(f.calls.length, names.length * 100, "No automatic retries after HTTP rejection")
})

test("Factory analysis separates timeout, transport failure and invalid successful responses", async () => {
  for (const [response, expected] of [
    [() => { throw new DOMException("deadline", "TimeoutError") }, /request timed out before an HTTP response/],
    [() => { throw new TypeError("fetch failed") }, /transport failed before receiving an HTTP response/],
    [() => new Response("not JSON"), /response.*invalid \(HTTP 200\)/],
  ]) {
    const f = await valuesFixture({ analysisAllowed: true, response })
    assert.match((await f.run("factory_server_logs", root)).content, expected)
    assert.equal(f.calls.length, 1)
  }
})

test("Chat administration uses native scoped transport, concrete errors and identical explicit retries", async () => {
  const tools = {}, hooks = [], calls = []
  let response = () => Response.json({ code: "unauthorized", message: "Explicit Chat administration permission for this resource is missing", request_id: command }, { status: 403 })
  await registerChatAnalysisTools({
    tool: { transform: callback => callback({ add: entry => { tools[entry.name] = entry } }) },
    session: {
      get: ({ sessionID }) => sessionID === "child" ? { id: "child", parentID: root } : { id: sessionID, metadata: { factory_command: command } },
      hook: (_, callback) => hooks.push(callback),
    },
  }, {
    grantFor: () => ({ analysis: true, token: "scoped-token", endpoint: "https://factory.example/values-runtime/runner/command" }),
    request: (url, options) => { calls.push({ url, options }); return response() },
  })
  const input = { request: { reason: "Retry original transition", operation: {
    action: "retry_transition", resource: command, body: {
      request_id: command, expected_revision: 9, previous_request: command,
      expected_proof: { container_id: "a".repeat(64), started_at: "original", frozen: true, observed_unix_ms: 10 },
      reason: "Original Runner is online",
    },
  } } }
  const run = sessionID => tools.factory_admin_manage.execute(input, { sessionID })
  const denied = JSON.parse((await run(root)).content)
  assert.equal(denied.status, 403)
  assert.match(denied.message, /permission/)
  assert.equal(calls.length, 1, "No automatic retry after denial")
  assert.equal(calls[0].url, "https://factory.example/chat-runtime/runner/command")
  assert.equal(calls[0].options.redirect, "error")
  assert.deepEqual(JSON.parse(calls[0].options.body), { action: "admin_manage", ...input })
  assert.match((await run("child")).content, /Not available/)
  assert.equal(calls.length, 1, "Subagents cannot invoke administrative tools")
  response = () => Response.json({ code: "revision_conflict", message: "Aggregate changed; reload before editing",
    current_revision: 10, request_id: command }, { status: 409 })
  assert.equal(JSON.parse((await run(root)).content).current_revision, 10)
  response = () => { throw new Error("transport closed after commit") }
  assert.match((await run(root)).content, /may have committed.*identical request_id/u)
  response = () => Response.json({ request_id: command, result: { state: "resume_requested" } })
  assert.equal(JSON.parse((await run(root)).content).result.state, "resume_requested")
  assert.equal(calls[2].options.body, calls[3].options.body)
  await tools.factory_admin_context.execute({ grant_root: command, project: "foreign" }, { sessionID: root })
  assert.deepEqual(JSON.parse(calls.at(-1).options.body), { action: "admin_context", grant_root: command })
  const intent = "a22a9807-25cb-4190-82a9-820aa3624bf4"
  const message = "c57a70df-15f8-4510-9da2-07ffcc8d6396"
  const change = { request: { reason: "Grundriss ändern", operation: { action: "message_intent",
    resource: intent, body: { command_id: command, request_id: message, prompt: "Auf 120 m² vergrößern" } } } }
  response = () => Response.json({ request_id: message, result: { command_id: command, state: "queued" } })
  assert.equal(JSON.parse((await tools.factory_admin_manage.execute(change, { sessionID: root })).content).result.state, "queued")
  assert.deepEqual(JSON.parse(calls.at(-1).options.body), { action: "admin_manage", ...change })
  for (const action of ["create_intent", "set_dependencies"]) {
    const request = { reason: "Plan anlegen", operation: { action, body: { request_id: message, depends_on: [intent] } } }
    await tools.factory_admin_manage.execute({ request }, { sessionID: root })
    assert.deepEqual(JSON.parse(calls.at(-1).options.body), { action: "intent_write", request })
    const before = calls.length
    await tools.factory_admin_manage.execute({ request }, { sessionID: "child" })
    assert.equal(calls.length, before)
  }
  const deletion = { request: { reason: "Alten Auftrag ausdrücklich löschen", operation: {
    action: "delete_intent", resource: intent, body: { request_id: message },
  } } }
  assert.ok(tools.factory_admin_manage.input.properties.request.properties.operation.properties.action.enum.includes("delete_intent"))
  response = () => Response.json({ request_id: message, result: { id: intent, status: "cancelled", files: [], images: [] } })
  const deleted = JSON.parse((await tools.factory_admin_manage.execute(deletion, { sessionID: root })).content)
  assert.equal(deleted.result.id, intent)
  assert.deepEqual(JSON.parse(calls.at(-1).options.body), { action: "admin_manage", ...deletion })
  const deletionBody = calls.at(-1).options.body
  await tools.factory_admin_manage.execute(deletion, { sessionID: root })
  assert.equal(calls.at(-1).options.body, deletionBody)
  const beforeDeletion = calls.length
  await tools.factory_admin_manage.execute(deletion, { sessionID: "child" })
  assert.equal(calls.length, beforeDeletion)
  response = () => Response.json({ intent: { delivery: { delivered_ms: 42, processed_ms: null } } })
  const receipt = await tools.factory_admin_context.execute({ intent, message }, { sessionID: root })
  assert.deepEqual(JSON.parse(calls.at(-1).options.body), { action: "admin_context", intent, message })
  assert.deepEqual(JSON.parse(receipt.content).intent.delivery, { delivered_ms: 42, processed_ms: null })
  const event = { sessionID: root, tools: { ...tools }, system: [] }
  for (const hook of hooks) await hook(event)
  assert.match(event.system[0].text, /visibility is not permission/)
  assert.match(event.system[0].text, /Optional MCP failures never block/)
  assert.ok(!tools.factory_admin_manage.input.properties.request.properties.operation.properties.action.enum.includes("start_release"))
  assert.ok(!tools.factory_admin_manage.input.properties.request.properties.operation.properties.action.enum.includes("answer_question"))
})

test("server logs enforce the response byte budget and never echo denied log bodies", async () => {
  const tools = {}, calls = []
  let content = JSON.stringify({ status: "ok", lines: [], next_cursor: "boot:0", has_more: false })
  let status = 200
  await registerChatAnalysisTools({
    tool: { transform: callback => callback({ add: entry => { tools[entry.name] = entry } }) },
    session: {
      get: ({ sessionID }) => ({ id: sessionID, metadata: { factory_command: command } }),
      hook: () => {},
    },
  }, {
    grantFor: () => ({ analysis: true, token: "opaque", endpoint: "https://factory.example/values-runtime/actor/command" }),
    request: (url, options) => { calls.push({ url, options }); return new Response(content, { status }) },
  })
  const run = () => tools.factory_server_logs.execute({}, { sessionID: root })
  assert.equal((await run()).content, content)
  assert.deepEqual(JSON.parse(calls[0].options.body), { action: "server_logs" })
  content = JSON.stringify({ lines: ["🌿".repeat(8192)] })
  assert.match((await run()).content, /response.*invalid \(HTTP 200\)/)
  content = "private log body"
  status = 401
  assert.match((await run()).content, /HTTP 401/)
  assert.equal(calls.length, 3)
})

test("non-Chat roots send only log selectors and check live authorization on every page", async () => {
  let enabled = false
  const f = await valuesFixture({ response: () => enabled ? Response.json({ events: [] }) : new Response(null, { status: 404 }) })
  const readPage = () => f.run("factory_project_log", root, { project: command, before: 12, action: "project", enabled: true })
  assert.match((await readPage()).content, /HTTP 404/)
  enabled = true
  assert.deepEqual(JSON.parse((await readPage()).content), { events: [] })
  enabled = false
  assert.match((await readPage()).content, /HTTP 404/)
  assert.equal(f.calls.length, 3)
  for (const { options } of f.calls) {
    assert.deepEqual(JSON.parse(options.body), { action: "project_log", project: command, before: 12 })
  }
  assert.match((await f.run("factory_read_session", root)).content, /Not available/)
})

test("values tools require the managed root and only the release role can publish", async () => {
  const f = await valuesFixture()
  assert.deepEqual(await f.visible(root), ["factory_project_log", "factory_server_logs", list, read, runners, logs])
  for (const id of ["child", "foreign"]) {
    assert.deepEqual(await f.visible(id), [])
    assert.match((await f.run(list, id)).content, /Not available/)
  }
  assert.match((await f.run(publish, root)).content, /Not available/)
  assert.equal(f.calls.length, 0)
  const release = await valuesFixture({ publishAllowed: true, response: () => new Response("discard this") })
  assert.deepEqual(await release.visible(root), ["factory_project_log", "factory_server_logs", list, read, publish, runners, logs])
  assert.equal((await release.run(publish, root, { key: "TOKEN", tag: "v1.2.3", repository: "other" })).content, "GitHub release published.")
  const [{ url, options }] = release.calls
  assert.equal(url, "https://factory.example/values-runtime/runner/command")
  assert.equal(options.redirect, "error")
  assert.equal(options.headers.authorization, "Bearer opaque")
  assert.deepEqual(JSON.parse(options.body), { action: "publish_github_release", key: "TOKEN", tag: "v1.2.3" })
})

test("Runner tools use the project grant, whitelist inputs and preserve concrete errors", async () => {
  const f = await valuesFixture({ response: () => Response.json({ status: "error", code: "runner_unreachable" }) })
  const input = { runner: command, lines: 20, since_ms: 10, until_ms: 100, cursor: "boot:1", path: "/etc/passwd", action: "publish_github_release" }
  assert.equal(JSON.parse((await f.run(logs, root, input)).content).code, "runner_unreachable")
  assert.equal(f.calls[0].url, "https://factory.example/runner-diagnostics-runtime/runner/command")
  assert.deepEqual(JSON.parse(f.calls[0].options.body), {
    runner: command, lines: 20, since_ms: 10, until_ms: 100, cursor: "boot:1",
  })
  assert.match((await f.run(logs, "child", input)).content, /not available/)
  assert.equal(f.calls.length, 1)
  const listing = await valuesFixture({ response: () => Response.json({ runners: [{ id: command, connection: "unreachable" }] }) })
  assert.equal(JSON.parse((await listing.run(runners, root)).content).runners.length, 1)
  assert.deepEqual(JSON.parse(listing.calls[0].options.body), {})
})

test("Runner tools reject excessive or malformed results and never echo denied responses", async () => {
  for (const response of [
    () => new Response("sensitive body", { status: 403 }),
    () => Response.json({ status: "ok", text: "x".repeat(32768) }),
    () => Response.json({ unexpected: "sensitive body" }),
  ]) {
    const f = await valuesFixture({ response })
    assert.doesNotMatch((await f.run(logs, root, { runner: command })).content, /sensitive body|xxxx/)
  }
})

test("tool listing projects metadata only and a denied read never echoes its body", async () => {
  const f = await valuesFixture({ response: () => Response.json({ entries: [{ key: "TOKEN", kind: "secret", description: "Publish", value: "discard this" }] }) })
  assert.deepEqual(JSON.parse((await f.run(list, root)).content), [{ key: "TOKEN", kind: "secret", description: "Publish" }])
  const denied = await valuesFixture({ response: () => new Response("discard this", { status: 404 }) })
  assert.equal((await denied.run(read, root, { key: "TOKEN", action: "list" })).content, "Not available for this Factory run or key. Check Values and Secrets grants. HTTP 404.")
  assert.deepEqual(JSON.parse(denied.calls[0].options.body), { action: "read", key: "TOKEN" })
})
