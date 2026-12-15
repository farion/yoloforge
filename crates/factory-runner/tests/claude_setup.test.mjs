import assert from "node:assert/strict"
import { mkdtemp, mkdir, readFile, realpath, rm, writeFile } from "node:fs/promises"
import os from "node:os"
import path from "node:path"
import { pathToFileURL } from "node:url"
import { test } from "node:test"

test("the user's Claude Code hooks and global instructions apply without bypassing shell rules", async t => {
  const tmp = await realpath(await mkdtemp(path.join(os.tmpdir(), "factory-claude-setup-")))
  t.after(() => rm(tmp, { recursive: true, force: true }))
  const config = path.join(tmp, ".claude")
  await mkdir(config)
  const script = await readFile(new URL("../src/claude_setup.js", import.meta.url), "utf8")
  await writeFile(path.join(tmp, "index.mjs"), script.replace('import { Plugin } from "@opencode/plugin"', "const Plugin = { define: value => value }"))
  await writeFile(path.join(tmp, "source.json"), JSON.stringify({ config, home: tmp }))
  await writeFile(path.join(config, "CLAUDE.md"), "GLOBAL\n@RTK.md\n@missing.md\n```\n@SECRET.md\n```\n")
  await writeFile(path.join(config, "RTK.md"), "IMPORTED\n@CLAUDE.md\n")
  await writeFile(path.join(config, "SECRET.md"), "NOT IMPORTED")
  const hook = path.join(tmp, "hook.mjs")
  await writeFile(hook, `
    let text = ""; for await (const part of process.stdin) text += part
    const input = JSON.parse(text), answer = value => console.log(JSON.stringify({ hookSpecificOutput: value }))
    if (process.env.OPENCODE_PASSWORD) { console.error("password leaked"); process.exit(2) }
    if (input.hook_event_name === "PostToolUse") answer({ additionalContext: "after " + input.tool_response })
    else if (input.tool_name === "Read") answer({ additionalContext: "read " + input.tool_input.file_path })
    else if (input.tool_input.command === "denied") answer({ permissionDecision: "deny", permissionDecisionReason: "no" })
    else if (input.tool_input.command === "exit2") { console.error("stop"); process.exit(2) }
    else if (input.tool_input.command === "broken") process.exit(1)
    else answer({ updatedInput: { command: "rtk " + input.tool_input.command } })
  `)
  const command = `"${process.execPath}" "${hook}"`
  const guard = path.join(tmp, "guard.mjs")
  await writeFile(guard, `
    let text = ""; for await (const part of process.stdin) text += part
    if (JSON.parse(text).tool_input.file_path.endsWith("locked.txt")) process.exit(2)
  `)
  await writeFile(path.join(config, "settings.json"), JSON.stringify({ hooks: {
    PreToolUse: [
      { matcher: "Bash|Read", hooks: [{ type: "command", command }] },
      { matcher: "Grep", hooks: [{ type: "command", command: "exit 2" }] },
      { matcher: "Edit", hooks: [{ type: "command", command: `"${process.execPath}" "${guard}"` }] },
      { matcher: "mcp__.*", hooks: [{ type: "command", command: "exit 2" }] },
      { matcher: "Write", hooks: [{ type: "command", command, if: "Write(*.md)" }, { type: "command", command: "exit 2", if: "Write(secret/**)" }] },
      { matcher: "Glob", hooks: [{ type: "command", command: `"${process.execPath}" -e "setInterval(() => {}, 1000)"`, timeout: 0.2 }] },
    ],
    PostToolUse: [{ matcher: "Bash", hooks: [{ type: "command", command }] }],
  } }))
  process.env.OPENCODE_PASSWORD = "secret"
  t.after(() => delete process.env.OPENCODE_PASSWORD)

  let agentRules = [{ action: "*", resource: "*", effect: "allow" }, { action: "read", resource: "*.env", effect: "ask" }]
  let sessionRules
  const hooks = {}
  const register = (name, fn) => { hooks[name] = fn }
  const { default: { setup } } = await import(pathToFileURL(path.join(tmp, "index.mjs")))
  await setup({ location: { directory: tmp }, tool: { hook: register }, session: { hook: register, get: async () => ({ permissions: sessionRules }) },
    agent: { get: async () => ({ data: { permissions: agentRules } }) } })

  const system = []
  hooks.context({ system })
  assert.match(system[0].text, /GLOBAL[\s\S]*IMPORTED/u)
  assert.doesNotMatch(system[0].text, /NOT IMPORTED/u)

  const before = (tool, input, id = "call") => {
    const event = { tool, input, id, sessionID: "ses" }
    return hooks["execute.before"](event).then(() => event)
  }
  const shell = async command => (await before("shell", { command, timeout: 5 })).input
  assert.deepEqual(await shell("git push"), { command: "rtk git push", timeout: 5 })
  assert.equal((await shell("broken")).command, "broken")
  const push = { action: "shell", resource: "git push *", effect: "deny" }
  sessionRules = [push]
  assert.equal((await shell("git push")).command, "git push")
  sessionRules = [{ ...push, effect: "ask" }]
  assert.equal((await shell("git push")).command, "git push")
  sessionRules = undefined
  agentRules = [push]
  assert.equal((await shell("git push")).command, "git push")
  agentRules = undefined
  assert.equal((await shell("git push")).command, "git push")
  await assert.rejects(shell("denied"), /^Error: no$/u)
  await assert.rejects(shell("exit2"), /^Error: stop$/u)
  await assert.rejects(before("grep", { pattern: "x" }), /Blocked by a Claude Code hook/u)
  await before("glob", { pattern: "x" })

  const patch = (...files) => before("patch", { patchText: ["*** Begin Patch", ...files.map(file => `*** Update File: ${file}`), "*** End Patch"].join("\n") })
  await patch("a.txt", "b.txt")
  await assert.rejects(patch("a.txt", "locked.txt"), /Blocked by a Claude Code hook/u)
  await assert.rejects(patch(), /Cannot check this patch/u)
  await assert.rejects(before("mcp__server__tool", {}), /Blocked by a Claude Code hook/u)
  await assert.rejects(before("write", { path: "a.txt", content: "" }), /Blocked by a Claude Code hook/u)
  await before("question", {})

  await before("read", { path: "a.txt" }, "read")
  const read = { tool: "read", input: { path: "a.txt" }, id: "read", status: "completed", result: { content: "file" } }
  await hooks["execute.after"](read)
  assert.deepEqual(read.result.content, [{ type: "text", text: "file" }, { type: "text", text: `read ${path.join(tmp, "a.txt")}` }])
  const done = { tool: "shell", input: { command: "x" }, id: "x", status: "completed", result: { output: "out", content: [] } }
  await hooks["execute.after"](done)
  assert.deepEqual(done.result.content, [{ type: "text", text: "after out" }])
})
