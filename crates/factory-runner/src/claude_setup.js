import { Plugin } from "@opencode/plugin"
import { spawn } from "node:child_process"
import { readFile } from "node:fs/promises"
import path from "node:path"
import { fileURLToPath } from "node:url"

// Claude Code hooks match on these names and read these input fields.
const tools = {
  shell: ["Bash", input => ({ command: input.command })],
  read: ["Read", (input, cwd) => ({ file_path: absolute(cwd, input.path), offset: input.offset, limit: input.limit })],
  edit: ["Edit", (input, cwd) => ({ file_path: absolute(cwd, input.path), old_string: input.oldString, new_string: input.newString, replace_all: input.replaceAll })],
  write: ["Write", (input, cwd) => ({ file_path: absolute(cwd, input.path), content: input.content })],
  glob: ["Glob", input => ({ pattern: input.pattern, path: input.path })],
  grep: ["Grep", input => ({ pattern: input.pattern, path: input.path, glob: input.include })],
  webfetch: ["WebFetch", input => ({ url: input.url })],
  websearch: ["WebSearch", input => ({ query: input.query })],
}
const inherited = ["PATH", "USER", "LANG", "LC_ALL", "SHELL", "TMPDIR", "TEMP", "TMP", "SystemRoot", "WINDIR", "COMSPEC", "PATHEXT"]

// A patch edits several files; Claude Code has no such tool, so its Edit hooks see each file.
function calls(tool, input, cwd) {
  if (tool !== "patch" && tool !== "apply_patch") {
    const [name, convert] = tools[tool] ?? [tool, input => input]
    return [{ tool_name: name, tool_input: convert(input, cwd) }]
  }
  const files = [...String(input.patchText ?? "").matchAll(/^\s*\*\*\* (?:(?:Add|Update|Delete) File|Move to):\s*(.+?)\s*$/gmu)]
  if (!files.length) throw new Error("Cannot check this patch against the Claude Code hooks")
  return files.map(([, file]) => ({ tool_name: "Edit", tool_input: { file_path: absolute(cwd, file), new_string: input.patchText } }))
}

const absolute = (cwd, file) => typeof file === "string" ? path.resolve(cwd, file) : file

function matches(matcher, name) {
  if (!matcher || matcher === "*") return true
  if (/^[\w\s|,-]+$/u.test(matcher)) return matcher.split(/[|,]/u).some(part => part.trim() === name)
  try { return new RegExp(matcher, "u").test(name) } catch { return false }
}

async function memory(file, home, seen = new Set()) {
  if (seen.has(file) || seen.size >= 50) return ""
  seen.add(file)
  const source = await readFile(file, "utf8").catch(error => {
    if (!["ENOENT", "EISDIR", "EACCES"].includes(error.code)) throw error
    return ""
  })
  const parts = [source]
  // shortcut: only imports on their own line, parse inline ones when someone needs them
  for (const [, target] of source.replace(/^```[\s\S]*?^```/gmu, "").matchAll(/^@(\S+)\s*$/gmu)) {
    parts.push(await memory(target.startsWith("~/") ? path.join(home, target.slice(2)) : path.resolve(path.dirname(file), target), home, seen))
  }
  return parts.filter(Boolean).join("\n\n")
}

function run(hook, input, env) {
  return new Promise(resolve => {
    const child = spawn(hook.command, { cwd: input.cwd, env, shell: true, windowsHide: true, detached: process.platform !== "win32" })
    const output = { stdout: "", stderr: "" }
    const finish = code => { clearTimeout(timer); resolve({ code, ...output }) }
    const timer = setTimeout(() => {
      try { process.platform === "win32" ? child.kill() : process.kill(-child.pid, "SIGKILL") } catch {}
      finish(null)
    }, (Number(hook.timeout) > 0 ? Number(hook.timeout) : 60) * 1000)
    for (const name of ["stdout", "stderr"]) child[name].setEncoding("utf8").on("data", data => {
      if (output[name].length < 100_000) output[name] += data
    })
    child.on("error", () => finish(null))
    child.on("close", finish)
    child.stdin.on("error", () => {}) // A hook may exit without reading its input.
    child.stdin.end(JSON.stringify(input))
  })
}

export default Plugin.define({
  id: "yoloforge.claude-setup",
  async setup(ctx) {
    const { config, home } = JSON.parse(await readFile(fileURLToPath(new URL("./source.json", import.meta.url)), "utf8"))
    const settings = JSON.parse(await readFile(path.join(config, "settings.json"), "utf8").catch(error => {
      if (error.code !== "ENOENT") throw error
      return "{}"
    }))
    const cwd = ctx.location.directory
    // The hooks start in the worktree; cmd.exe must not prefer a program from the repository.
    const env = { HOME: home, USERPROFILE: home, CLAUDE_PROJECT_DIR: cwd, NoDefaultCurrentDirectoryInExePath: "1" }
    if (path.resolve(config) !== path.join(home, ".claude")) env.CLAUDE_CONFIG_DIR = config
    for (const key of inherited) if (process.env[key] !== undefined) env[key] = process.env[key]

    const fire = async (name, event, extra) => {
      const groups = settings.disableAllHooks === true ? [] : settings.hooks?.[name] ?? []
      if (!groups.length) return []
      const jobs = calls(event.tool, event.input ?? {}, cwd).flatMap(call => groups
        .filter(group => matches(group.matcher, call.tool_name)).flatMap(group => group.hooks ?? [])
        .filter(hook => hook.type === "command" && typeof hook.command === "string" && (!hook.if || name === "PreToolUse"))
        .map(hook => [hook, {
          session_id: event.sessionID, transcript_path: "", cwd, permission_mode: "default", hook_event_name: name,
          tool_use_id: event.id, ...call, ...extra,
        }]))
      const results = await Promise.all(jobs.map(async ([hook, input]) => {
        const result = run(hook, input, env)
        if (hook.async) return
        const { code, stdout, stderr } = await result
        if (code === 2) return { block: stderr.trim() || "Blocked by a Claude Code hook" }
        if (code !== 0) return
        let answer
        try { answer = JSON.parse(stdout) } catch { return }
        const specific = answer?.hookSpecificOutput ?? {}
        const decision = specific.permissionDecision
        // Nobody may be watching, so a hook that wants to ask blocks instead of passing silently.
        const block = ["deny", "ask"].includes(decision) || answer?.decision === "block" || answer?.continue === false
        // `if` cannot be evaluated here. Such a guard runs for every matching call, but may only block.
        if (hook.if && !block) return
        return {
          block: block ? specific.permissionDecisionReason || answer.reason || answer.stopReason || "Blocked by a Claude Code hook" : undefined,
          command: specific.updatedInput?.command,
          context: specific.additionalContext,
        }
      }))
      return results.filter(Boolean)
    }

    // OpenCode checks its rules only on the rewritten command, so `git push *` would miss
    // `rtk git push`. Where a rule singles out shell commands, the command stays as typed.
    const mayRewrite = async event => {
      try {
        const agent = await ctx.agent.get({ agentID: event.agent })
        const session = await ctx.session.get({ sessionID: event.sessionID })
        return ![...(agent.data ?? agent).permissions, ...session.permissions ?? []].some(rule =>
          rule.effect !== "allow" && rule.resource !== "*" && (rule.action === "shell" || /[*?]/u.test(rule.action)))
      } catch { return false }
    }

    const contexts = new Map()
    await ctx.tool.hook("execute.before", async event => {
      const results = await fire("PreToolUse", event)
      const blocked = results.find(result => result.block)
      if (blocked) throw new Error(blocked.block)
      const context = results.map(result => result.context).filter(Boolean)
      if (context.length) contexts.set(event.id, context)
      const command = results.map(result => result.command).find(command => typeof command === "string" && command.trim())
      if (event.tool === "shell" && command && command !== event.input.command && await mayRewrite(event)) {
        event.input = { ...event.input, command }
      }
    })
    await ctx.tool.hook("execute.after", async event => {
      const before = contexts.get(event.id) ?? []
      contexts.delete(event.id)
      if (event.status !== "completed") return
      const results = await fire("PostToolUse", event, { tool_response: event.result.output ?? event.result.content })
      const text = [...before, ...results.flatMap(result => [result.block, result.context])].filter(Boolean).join("\n\n")
      if (!text) return
      const content = typeof event.result.content === "string" ? [{ type: "text", text: event.result.content }] : event.result.content ?? []
      event.result = { ...event.result, content: [...content, { type: "text", text }] }
    })

    const instructions = await memory(path.join(config, "CLAUDE.md"), home)
    if (instructions.trim()) await ctx.session.hook("context", event => {
      event.system.push({ type: "text", text: `The user's global instructions from Claude Code:\n\n${instructions}` })
    })
  },
})
