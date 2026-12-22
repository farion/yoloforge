import test from "node:test"
import assert from "node:assert/strict"
import { registerOrchestratorTools } from "../src/factory_orchestrator_tools.js"

test("Orchestrator keeps Factory runner inventory but removes project tools and MCPs", async () => {
  const tools = new Map([
    ["shell", {}], ["read", {}], ["patch", {}], ["task", {}], ["webfetch", {}],
    ["factory_read_value", {}], ["factory_list_runners", {}], ["mcp_external", {}],
  ])
  const mcps = new Map([["offline", {}], ["required-historically", {}]])
  const hooks = []
  let registered = false
  const ctx = {
    tool: { transform: async fn => fn({
      list: () => [...tools.keys()].map(id => ({ id })),
      remove: id => tools.delete(id),
    }) },
    mcp: { transform: async fn => fn({ list: () => [...mcps], remove: id => mcps.delete(id) }) },
    session: { hook: async (name, fn) => { assert.equal(name, "context"); hooks.push(fn) } },
  }
  await registerOrchestratorTools(ctx, async actual => {
    assert.equal(actual, ctx)
    registered = true
  })
  assert.ok(registered)
  assert.deepEqual([...tools.keys()], ["factory_list_runners"])
  assert.equal(mcps.size, 0)
  // Later MCP refreshes/native registrations cannot leak into a model turn.
  const event = { tools: { factory_list_runners: {}, shell: {}, mcp_late: {}, task: {} } }
  for (const hook of hooks) await hook(event)
  assert.deepEqual(Object.keys(event.tools), ["factory_list_runners"])
})
