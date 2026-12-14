import assert from "node:assert/strict"
import { readFile } from "node:fs/promises"
import test from "node:test"

const source = await readFile(new URL("../src/project_knowledge_tool.js", import.meta.url), "utf8")
const { registerProjectKnowledge } = await import(`data:text/javascript;base64,${Buffer.from(source).toString("base64")}`)
const name = "factory_project_knowledge"
const command = "00000000-0000-4000-8000-000000000001"
const root = `ses_factory_${command.replaceAll("-", "")}`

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
  return { requests, async visible(sessionID) {
    const tools = { [name]: tool, other: {} }
    await hook({ tools, sessionID })
    assert.ok(tools.other)
    return name in tools
  }, execute: (sessionID, input = { query: "tests" }) => tool.execute(input, { sessionID }) }
}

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
    assert.match((await (await fixture(options)).execute(root)).content, /could not be retrieved/)
  }
})
