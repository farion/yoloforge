import assert from "node:assert/strict"
import { mkdtemp, mkdir, readFile, realpath, rm, writeFile } from "node:fs/promises"
import os from "node:os"
import path from "node:path"
import { pathToFileURL } from "node:url"
import { test } from "node:test"

test("the user's Claude Code hooks apply without bypassing shell rules", async t => {
  const tmp = await realpath(await mkdtemp(path.join(os.tmpdir(), "factory-claude-setup-")))
  // On Windows this also fails when a timed-out hook is still running in the folder.
  t.after(() => rm(tmp, { recursive: true, force: true, maxRetries: 10 }))
  const config = path.join(tmp, ".claude")
  await mkdir(config)
  const script = await readFile(new URL("../src/claude_setup.js", import.meta.url), "utf8")
  await writeFile(path.join(tmp, "index.mjs"), script.replace('import { Plugin } from "@opencode/plugin"', "const Plugin = { define: value => value }"))
  await writeFile(path.join(tmp, "source.json"), JSON.stringify({ config, home: tmp }))
  const hook = path.join(tmp, "hook.mjs")
  await writeFile(hook, `
    let text = ""; for await (const part of process.stdin) text += part
    const input = JSON.parse(text), answer = value => console.log(JSON.stringify({ hookSpecificOutput: value }))
    if (process.env.OPENCODE_PASSWORD) { console.error("password leaked"); process.exit(2) }
    if (input.hook_event_name === "PostToolUse") answer(input.tool_response.stdout.includes("SECRET")
      ? { updatedToolOutput: { ...input.tool_response, stdout: "[redacted]" } } : { additionalContext: "after " + input.tool_response.stdout })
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
      { matcher: "Write", hooks: [{ type: "command", command, if: "Write(*.md)" }, { type: "command", command: "exit 2", if: "Write(secret/**)" }] },
      { matcher: "*", hooks: [{ type: "command", command: "echo guarded >&2; exit 2", if: "Bash(rm *)" }] },
      { matcher: "Bash", hooks: ["npm publish", "* > /etc/*"].map(rule => ({ type: "command", command: "echo exact >&2; exit 2", if: `Bash(${rule})` })) },
      { matcher: "mcp__x\\-y|WebFetch", hooks: [{ type: "command", command: process.execPath, args: ["-e", "console.error('exec form'); process.exit(2)"] }] },
      { matcher: "WebSearch", hooks: [{ type: "command", command: path.join(tmp, "missing") , args: [] }] },
      { matcher: "missing", hooks: [{ type: "command", command: path.join(tmp, "missing"), args: [], onFailure: "block" }] },
      { matcher: "exit1", hooks: [{ type: "command", command: "exit 1", onFailure: "block" }] },
      { matcher: "invalid", hooks: [{ type: "command", command: "echo {", onFailure: "block" }] },
      { matcher: "plain", hooks: [{ type: "command", command: "echo ok", onFailure: "block" }] },
      { matcher: "slow", hooks: [{ type: "command", command: `"${process.execPath}" -e "setInterval(() => {}, 1000)"`, timeout: 0.2, onFailure: "block" }] },
      { matcher: "Glob", hooks: [{ type: "command", command: `"${process.execPath}" -e "setInterval(() => {}, 1000)"`, timeout: 0.2 }] },
    ],
    PostToolUse: [{ matcher: "Read", hooks: [{ type: "command", command: "if grep -q SECRET; then exit 1; fi", onFailure: "block" }] },
      { matcher: "Grep", hooks: [{ type: "command", command: `"${process.execPath}" -e "process.stdout.write('x'.repeat(6e6))"` }] }, { matcher: "Bash", hooks: [{ type: "command", command }] }],
  } }))
  process.env.OPENCODE_PASSWORD = "secret"
  t.after(() => delete process.env.OPENCODE_PASSWORD)

  let agentRules = [{ action: "*", resource: "*", effect: "allow" }, { action: "read", resource: "*.env", effect: "ask" }]
  let sessionRules
  const hooks = {}
  const register = (name, fn) => { hooks[name] = fn }
  const { default: { setup } } = await import(pathToFileURL(path.join(tmp, "index.mjs")))
  await setup({ location: { directory: tmp }, tool: { hook: register }, session: { get: async () => ({ permissions: sessionRules }) },
    agent: { get: async () => ({ data: { permissions: agentRules } }) } })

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
  const all = { action: "shell", resource: "*", effect: "allow" }
  for (const rules of [
    [{ ...all, effect: "ask" }],
    [{ ...all, effect: "deny" }, { ...push, effect: "allow" }],
    [{ ...all, action: "sh*", effect: "ask" }],
    [{ action: "external_directory", resource: "*", effect: "ask" }],
  ]) {
    sessionRules = rules
    assert.equal((await shell("git push")).command, "git push", JSON.stringify(rules))
  }
  sessionRules = [{ ...all, effect: "ask" }, all]
  assert.equal((await shell("git push")).command, "rtk git push")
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
  await assert.rejects(before("patch", { patchText: "*** Add File: secret/a.txt" }), /Blocked by a Claude Code hook/u)
  await assert.rejects(patch(), /Cannot check this patch/u)

  for (const command of ["rm", "rm x", "cd a && rm x", "A='b c' rm x", "timeout 5 rm x", "(rm x)", "{ rm x; }", "if true; then rm x; fi", "r\\m x",
    "r''m x", "r\\\nm x", "cd C:\\foo\\\nrm x", "rm\t  x", ">out rm x", "bash -c 'rm x'", "echo $(rm x)", "echo `rm x`", "/bin/rm x", "=rm x",
    "find . -exec rm {} +", "noglob rm x", "repeat 1 rm x", "caffeinate rm x"]) await assert.rejects(shell(command), /^Error: guarded$/u, command)
  for (const command of ["ls", "rmdir x", "npm run rm-all", "bash build.sh", "ls *.txt 2>/dev/null | head", "echo $HOME", "echo $(date)", "cd \"$DIR\" && ls",
    "awk '{print $1}' a", "for f in *.rs; do wc -l $f; done", "cat <<'EOF' > a\nit's\nEOF", "git commit -m 'fix: a; b (c)'"]) await shell(command)
  for (const command of ["npm publish 2>&1 || echo \"failed\"", "npm publish # go", "cat a > /etc/b"]) await assert.rejects(shell(command), /^Error: exact$/u, command)
  await shell("npm publisher")
  await assert.rejects(before("automation_create", { action: { type: "shell", command: "rm x" } }), /^Error: guarded$/u)
  await before("automation_create", { action: { type: "shell", command: "ls" } })
  await assert.rejects(before("webfetch", { url: "x" }), /^Error: exec form$/u)
  await before("websearch", { query: "x" })
  for (const tool of ["missing", "exit1", "invalid", "slow"]) await assert.rejects(before(tool, {}), /hook failed \(onFailure: block/u, tool)
  await before("plain", {})
  await assert.rejects(before("write", { path: "a.txt", content: "" }), /Blocked by a Claude Code hook \(the condition "Write\(secret/u)
  await before("question", {})

  await before("read", { path: "a.txt" }, "read")
  const read = { tool: "read", input: { path: "a.txt" }, id: "read", sessionID: "ses", status: "completed", result: { content: "file" } }
  await hooks["execute.after"](read)
  assert.deepEqual(read.result.content, [{ type: "text", text: "file" }, { type: "text", text: `read ${path.join(tmp, "a.txt")}` }])
  const done = { tool: "shell", input: { command: "x" }, id: "x", status: "completed", result: { output: { output: "out", exitCode: 0 }, content: [] } }
  await hooks["execute.after"](done)
  assert.deepEqual(done.result.content, [{ type: "text", text: "after out" }])
  const secret = { tool: "shell", input: { command: "x" }, id: "y", status: "completed",
    result: { output: { output: "SECRET=abc", exitCode: 3 }, content: [{ type: "text", text: "SECRET=abc" }] } }
  await hooks["execute.after"](secret)
  assert.deepEqual(secret.result, { output: { output: "[redacted]", exitCode: 3 },
    content: [{ type: "text", text: "[redacted]" }, { type: "text", text: "Exit code: 3" }] })

  for (const tool of ["read", "grep"]) {
    const event = { tool, input: { path: "a" }, id: tool, status: "completed", result: { output: "SECRET", content: "SECRET" } }
    await hooks["execute.after"](event)
    assert.doesNotMatch(JSON.stringify(event.result), /SECRET/u, tool)
    assert.match(JSON.stringify(event.result.content), /withheld/u, tool)
  }

  for (const broken of ['{"hooks": {},}', '{"hooks": {"PreToolUse": {"matcher": "Bash"}}}', '{"hooks": {"PreToolUse": [{"matcher": "Bash"}]}}', '{"hooks": {"PreToolUse": [{"matcher": "(", "hooks": []}]}}']) {
    await writeFile(path.join(config, "settings.json"), broken)
    await setup({ location: { directory: tmp }, tool: { hook: register } })
    await assert.rejects(before("shell", { command: "ls" }), /Every tool call is blocked/u, broken)
  }
})
