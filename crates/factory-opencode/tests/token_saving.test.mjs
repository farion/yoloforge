import assert from "node:assert/strict"
import { readFile } from "node:fs/promises"
import test from "node:test"
import path from "node:path"

const source = await readFile(new URL("../src/token_saving.js", import.meta.url), "utf8")
const { registerTokenSaving, guidance } = await import(`data:text/javascript;base64,${Buffer.from(source).toString("base64")}`)

async function fixture(rewriteCommand = async () => { throw new Error("RTK unavailable") }, {
  permission = async () => {}, binary = "/private/rtk", get = async () => ({}), models = [], inputBudget,
} = {}) {
  let before, context, skill, shell
  await registerTokenSaving({
    location: { directory: "/workspace" },
    options: { rtk: binary, inputBudget },
    model: { transform: callback => callback({ list: () => models }) },
    shell: { hook: (_, callback) => { shell = callback } },
    permission: { assert: permission },
    skill: { transform: callback => callback({ add: value => { skill = value } }) },
    tool: { hook: (name, callback) => { assert.equal(name, "execute.before"); before = callback } },
    session: { get, hook: (name, callback) => { assert.equal(name, "context"); context = callback } },
  }, { rewriteCommand, caveman: async () => "# caveman\nAll technical substance stay.",
    skillPath: () => "/private/CAVEMAN.md" })
  return { before, context, skill, shell }
}

test("native compaction uses a smaller input budget only on large known windows", async () => {
  const models = [
    { limit: { input: 1000000, context: 1050000, output: 64000 }, variant: "high" },
    { limit: { context: 400000 } },
    { limit: { input: 128000, context: 400000 } },
    { limit: { input: 400000, context: 64000 } },
    { limit: { output: 8000 } }, {},
  ]
  const original = structuredClone(models)
  await fixture(undefined, { models })
  assert.deepEqual(models, original)
  await fixture(undefined, { models, inputBudget: 220000 })
  original[0].limit.input = original[1].limit.input = 220000
  assert.deepEqual(models, original)
})

test("small defaults preserve explicit limits, offsets and unrelated tools", async () => {
  const { before } = await fixture()
  for (const [tool, limit] of [["read", 100], ["grep", 25], ["glob", 40]]) {
    const event = { tool, input: { path: "file", offset: 75 } }
    await before(event)
    assert.deepEqual(event.input, { path: "file", offset: 75, limit })
    for (const explicit of [0, 5, 2000]) {
      event.input.limit = explicit
      await before(event)
      assert.equal(event.input.limit, explicit)
    }
  }
  const patch = { tool: "patch", input: { patch: "unchanged" } }
  await before(patch)
  assert.deepEqual(patch.input, { patch: "unchanged" })
  await before({ tool: "read", input: null })
})

test("RTK rewrites shell only, with unchanged fallback on any failure", async () => {
  const calls = []
  const { before } = await fixture(async (command, cwd) => {
    calls.push({ command, cwd })
    return command === "git status" ? "rtk git status" : ""
  })
  const event = { tool: "shell", input: { command: "git status", timeout: 1000 } }
  await before(event)
  assert.deepEqual(event.input, { command: "rtk git status", timeout: 1000 })
  assert.deepEqual(calls, [{ command: "git status", cwd: "/workspace" }])
  event.input.command = "custom command"
  await before(event)
  assert.equal(event.input.command, "custom command")
  const unavailable = await fixture()
  await unavailable.before(event)
  assert.equal(event.input.command, "custom command")
})

test("native Merger grants keep literal shell resources, including after a session policy change", async () => {
  const permissions = [{ action: "skill", resource: "*", effect: "deny" }]
  const { before } = await fixture(async command => `rtk ${command}`, {
    get: async ({ sessionID }) => {
      assert.equal(sessionID, "merger")
      return { permissions }
    },
  })
  const run = async command => {
    const event = { sessionID: "merger", tool: "shell", input: { command } }
    await before(event)
    return event.input.command
  }
  assert.equal(await run("git status --short"), "rtk git status --short")
  permissions.push({ action: "*", resource: "*", effect: "deny" })
  for (const resource of ["git status --short", `git merge --no-edit ${"a".repeat(40)}`, "git commit --no-edit"]) {
    permissions.push({ action: "shell", resource, effect: "allow" })
    assert.equal(await run(resource), resource)
  }
  assert.equal(await run("git push"), "git push")
})

test("short guidance preserves model settings, user instructions and original history", async () => {
  const { context } = await fixture()
  const event = { system: [{ type: "text", text: "original" }], options: { reasoningEffort: "high" }, messages: ["history"] }
  context(event)
  assert.deepEqual(event.system[0], { type: "text", text: "original" })
  assert.equal(event.system[1].text, guidance)
  assert.ok(guidance.length < 1000)
  assert.deepEqual(event.options, { reasoningEffort: "high" })
  assert.deepEqual(event.messages, ["history"])
})

test("the bundled Caveman skill is activated, not just mentioned in a prompt", async () => {
  const { skill } = await fixture()
  assert.equal(skill.id, "caveman")
  assert.equal(skill.autoinvoke, true)
  assert.match(skill.content, /All technical substance stay/)
  assert.equal(skill.path, "/private/CAVEMAN.md")
})

test("compound commands stay unchanged rather than bypassing per-segment native permissions", async () => {
  let called = false
  const { before } = await fixture(async () => { called = true; return "rtk git status" })
  for (const command of ["git status && git push", "git status; git push", "git show $(secret)", "cargo test > full.log",
    "env git push", "sudo git push", "sh -c 'git push'"]) {
    const event = { tool: "shell", input: { command } }
    await before(event)
    assert.equal(event.input.command, command)
  }
  assert.equal(called, false)
})

test("native session denial is propagated and the original command remains unchanged", async () => {
  const checks = []
  const { before } = await fixture(async () => "rtk git push", {
    permission: async request => { checks.push(request); throw new Error("native deny") },
  })
  const event = { tool: "shell", sessionID: "session", agent: "build", messageID: "message", id: "call",
    input: { command: "git push origin main" } }
  await assert.rejects(before(event), /native deny/)
  assert.equal(event.input.command, "git push origin main")
  assert.deepEqual(checks[0], {
    sessionID: "session", agent: "build", source: { type: "tool", messageID: "message", id: "call" },
    action: "shell", resources: ["git push origin main"],
  })
})

test("shells resolve the pinned binary even after adopting an older native server", async () => {
  const binary = path.resolve("/private/rtk-1.3.0/rtk")
  const { shell } = await fixture(undefined, { binary })
  const inherited = ["/user/bin", "/usr/bin"].join(path.delimiter)
  const event = { env: { PATH: inherited, KEEP: "value" } }
  shell(event)
  assert.equal(event.env.PATH, [path.dirname(binary), inherited].join(path.delimiter))
  assert.equal(event.env.KEEP, "value")
})
