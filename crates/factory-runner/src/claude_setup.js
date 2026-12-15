import { Plugin } from "@opencode/plugin"
import { spawn, spawnSync } from "node:child_process"
import { existsSync } from "node:fs"
import { readFile } from "node:fs/promises"
import os from "node:os"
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

// A patch edits several files; Claude Code has no such tool, so Edit hooks see each file and Write hooks each new one.
function calls(tool, input, cwd) {
  // Code Mode can schedule shell commands without the shell tool; Bash hooks must see them too.
  if (tool === "automation_create" && input.action?.type === "shell") {
    return [{ tool_name: "Bash", tool_input: { command: input.action.command } }, { tool_name: tool, tool_input: input }]
  }
  if (tool !== "patch" && tool !== "apply_patch") {
    const [name, convert] = tools[tool] ?? [tool, input => input]
    return [{ tool_name: name, tool_input: convert(input, cwd) }]
  }
  const files = [...String(input.patchText ?? "").matchAll(/^\s*\*\*\* ((?:Add|Update|Delete) File|Move to):\s*(.+?)\s*$/gmu)]
  if (!files.length) throw new Error("Cannot check this patch against the Claude Code hooks")
  return files.flatMap(([, kind, file]) => {
    const file_path = absolute(cwd, file)
    const edit = { tool_name: "Edit", tool_input: { file_path, new_string: input.patchText } }
    return kind === "Add File" || kind === "Move to" ? [edit, { tool_name: "Write", tool_input: { file_path, content: input.patchText } }] : [edit]
  })
}

const absolute = (cwd, file) => typeof file === "string" ? path.resolve(cwd, file.replace(/^~(?=$|[\\/])/u, () => os.homedir())) : file

function matches(matcher, name) {
  if (!matcher || matcher === "*") return true
  if (/^[\w\s|,-]+$/u.test(matcher)) return matcher.split(/[|,]/u).some(part => part.trim() === name)
  return new RegExp(matcher).test(name)
}

// A broken entry must not silently drop a guard, so the whole file counts as unreadable then.
function checkHooks(settings) {
  for (const name of ["PreToolUse", "PostToolUse"]) for (const group of settings.hooks?.[name] ?? []) {
    if (!Array.isArray(group.hooks)) throw new Error("hooks must be a list")
    matches(group.matcher, "")
  }
  return settings
}

const globSource = pattern => pattern.replace(/[\\^$.+?()[\]{}|]/gu, "\\$&").replaceAll("*", ".*")
const glob = (pattern, text) => new RegExp(`^${globSource(pattern)}$`, "su").test(text)

// Best effort, like `if` in Claude Code: any word may be the program, because wrappers such as `sudo` or
// `find -exec` cannot all be known. So `rm *` also matches `git rm x`, but no computed names such as `$X`.
function bashMatches(pattern, command) {
  const line = text => text.trim().replace(/\s+/gu, " ")
  const source = globSource(line(pattern.replace(/:\*$/u, " *"))).replace(/ \.\*$/u, "(?: .*)?")
  const found = new RegExp(`(?:^| )${source}(?= |$)`, "su")
  return ["", "\n"].some(join => {
    const parts = command.replace(/\\\r?\n/gu, join).replace(/["'\\]/gu, "").split(/[;|&\n()<>{}$`]/u).map(line)
    return [line(command), ...parts, ...parts.map(part => part.replace(/(^| )(?:=|\S*\/)(?=\S)/gu, "$1"))].some(part => found.test(part))
  })
}

// Claude Code applies Edit and Read rules to these tools as well.
const covers = { Edit: ["Write"], Read: ["Glob", "Grep"] }

// Returns undefined for conditions that cannot be evaluated here, such as file patterns.
function condition(rule, call) {
  if (rule === undefined) return true
  const [, name, pattern] = /^([\w-]+)(?:\((.*)\))?$/su.exec(rule) ?? []
  if (!name) return undefined
  if (name !== call.tool_name && !covers[name]?.includes(call.tool_name)) return false
  if (pattern === undefined || pattern === "*") return true
  return name === "Bash" ? bashMatches(pattern, String(call.tool_input.command)) : undefined
}

// Claude Code runs hooks with Git Bash on Windows, or PowerShell without it.
const shell = hook => process.platform !== "win32" || (hook.shell !== "powershell"
  && [process.env.CLAUDE_CODE_GIT_BASH_PATH, "C:\\Program Files\\Git\\bin\\bash.exe"].find(file => file && existsSync(file)) || "powershell.exe")

// Hooks get their own process group, so a timeout or a regular end of OpenCode also stops their children.
// shortcut: the runner stops OpenCode with SIGKILL, which leaves a running hook behind; needs SIGTERM there to fix.
const running = new Set()
function stop(child) {
  // Windows has no process groups: killing only the shell would leave the hook itself running.
  if (process.platform === "win32") {
    if (child.pid) spawnSync(`${process.env.SystemRoot ?? "C:\\Windows"}\\System32\\taskkill.exe`, ["/pid", String(child.pid), "/t", "/f"], { stdio: "ignore", windowsHide: true, timeout: 10_000 })
  } else try { process.kill(-child.pid, "SIGKILL") } catch {}
}
process.on("exit", () => running.forEach(stop))

function run(hook, input, env) {
  return new Promise(resolve => {
    const options = { cwd: env.CLAUDE_PROJECT_DIR, env, windowsHide: true, detached: process.platform !== "win32" }
    const child = Array.isArray(hook.args) ? spawn(hook.command, hook.args.map(String), options) : spawn(hook.command, { ...options, shell: shell(hook) })
    running.add(child)
    const output = { stdout: "", stderr: "" }
    let truncated = false
    const finish = code => { clearTimeout(timer); running.delete(child); resolve({ code, truncated, ...output }) }
    const timer = setTimeout(() => {
      stop(child)
      child.stdout.destroy()
      child.stderr.destroy()
      finish(null)
    }, (Number(hook.timeout) > 0 ? Number(hook.timeout) : 600) * 1000)
    for (const name of ["stdout", "stderr"]) child[name].setEncoding("utf8").on("data", data => {
      if (output[name].length < 5_000_000) output[name] += data
      else truncated = true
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
    let settings
    try {
      settings = checkHooks(JSON.parse(await readFile(path.join(config, "settings.json"), "utf8").catch(error => {
        if (error.code !== "ENOENT") throw error
        return "{}"
      })) ?? {})
    } catch {
      // Failing here would only drop this plugin, and with it every guard.
      await ctx.tool.hook("execute.before", async () => {
        throw new Error(`Cannot read the Claude Code hooks in ${path.join(config, "settings.json")}. Every tool call is blocked until the file is valid and the runner is restarted.`)
      })
      return
    }
    const cwd = ctx.location.directory
    // The hooks start in the worktree; cmd.exe must not prefer a program from the repository.
    const env = { HOME: home, USERPROFILE: home, CLAUDE_PROJECT_DIR: cwd, NoDefaultCurrentDirectoryInExePath: "1" }
    if (path.resolve(config) !== path.join(home, ".claude")) env.CLAUDE_CONFIG_DIR = config
    for (const key of inherited) if (process.env[key] !== undefined) env[key] = process.env[key]

    const fire = async (name, event, extra) => {
      const groups = settings.disableAllHooks === true ? [] : settings.hooks?.[name] ?? []
      if (!groups.length) return []
      const workdir = event.tool === "shell" ? absolute(cwd, event.input?.workdir) : undefined
      const jobs = calls(event.tool, event.input ?? {}, cwd).flatMap(call => groups
        .filter(group => matches(group.matcher, call.tool_name)).flatMap(group => group.hooks ?? [])
        .filter(hook => hook.type === "command" && typeof hook.command === "string")
        .map(hook => [hook, condition(hook.if, call), call])
        // A guard whose condition stays open runs for every matching call, but may only block.
        .filter(([, applies]) => applies || applies === undefined && name === "PreToolUse")
        .map(([hook, applies, call]) => [hook, applies, {
          session_id: event.sessionID, transcript_path: "", cwd: workdir ?? cwd, permission_mode: "default", hook_event_name: name,
          tool_use_id: event.id, ...call, ...extra,
        }]))
      const results = await Promise.all(jobs.map(async ([hook, applies, input]) => {
        const unclear = applies ? "" : ` (the condition "${hook.if}" cannot be checked here, so this hook blocks every ${input.tool_name} call it matches)`
        const result = run(hook, input, env)
        if (hook.async) return void result.catch(() => {})
        const { code, stdout, stderr, truncated } = await result
        if (code === 2) return { block: (stderr.trim() || "Blocked by a Claude Code hook") + unclear }
        const failed = truncated || hook.onFailure === "block"
          ? { block: "A Claude Code hook failed (onFailure: block, or its answer was too long)", withhold: true } : undefined
        if (code !== 0 || truncated) return failed
        let answer
        try { answer = JSON.parse(stdout) } catch { return stdout.trim().startsWith("{") ? failed : undefined }
        const specific = answer?.hookSpecificOutput ?? {}
        const decision = specific.permissionDecision
        // Nobody may be watching, so a hook that wants to ask blocks instead of passing silently.
        const block = ["deny", "ask"].includes(decision) || answer?.decision === "block" || answer?.continue === false
        if (!applies && !block) return
        return {
          block: block ? (specific.permissionDecisionReason || answer.reason || answer.stopReason || "Blocked by a Claude Code hook") + unclear : undefined,
          command: specific.updatedInput?.command,
          context: specific.additionalContext,
          output: specific.updatedToolOutput,
        }
      }))
      return results.filter(Boolean)
    }

    // OpenCode checks its rules only on the rewritten command: `git push *` would miss `rtk git push`,
    // and "always allow" would save `rtk *`. So rewrite only where every command is allowed anyway.
    const mayRewrite = async event => {
      try {
        const agent = await ctx.agent.get({ agentID: event.agent })
        const session = await ctx.session.get({ sessionID: event.sessionID })
        const rules = [...(agent.data ?? agent).permissions, ...session.permissions ?? []]
        const open = action => {
          const relevant = rules.filter(rule => glob(rule.action, action))
          const last = relevant.findLastIndex(rule => rule.resource === "*")
          return relevant.slice(last).every(rule => rule.effect === "allow") && last >= 0
        }
        return open("shell") && open("external_directory")
      } catch { return false }
    }

    const contexts = new Map()
    let warned = false
    await ctx.tool.hook("execute.before", async event => {
      const results = await fire("PreToolUse", event)
      const blocked = results.find(result => result.block)
      if (blocked) throw new Error(blocked.block)
      const context = results.map(result => result.context).filter(Boolean)
      if (context.length) contexts.set(`${event.sessionID}:${event.id}`, context)
      const command = results.map(result => result.command).find(command => typeof command === "string" && command.trim())
      if (event.tool === "shell" && command && command !== event.input.command) {
        if (await mayRewrite(event)) event.input = { ...event.input, command }
        else if (!warned) {
          warned = true
          console.error("Claude Code hooks may not rewrite shell commands here, because a permission rule restricts them")
        }
      }
    })
    await ctx.tool.hook("execute.after", async event => {
      const key = `${event.sessionID}:${event.id}`
      const before = contexts.get(key) ?? []
      contexts.delete(key)
      if (event.status !== "completed") return
      const output = event.result.output
      const bash = event.tool === "shell" && typeof output?.output === "string"
      const results = await fire("PostToolUse", event, { tool_response: bash
        ? { stdout: output.output, stderr: "", interrupted: false, isImage: false } : output ?? event.result.content })
      // A failed guard may have been the one that redacts, so the model gets no output at all.
      const updated = results.some(result => result.withhold) ? "[Output withheld: a Claude Code hook failed]"
        : results.findLast(result => result.output !== undefined)?.output
      if (updated !== undefined) {
        const shown = bash && typeof updated === "object" ? [updated?.stdout, updated?.stderr].filter(Boolean).join("\n")
          : typeof updated === "string" ? updated : JSON.stringify(updated)
        const exit = bash && output.exitCode ? [{ type: "text", text: `Exit code: ${output.exitCode}` }] : []
        event.result = { ...event.result, output: bash ? { ...output, output: shown } : updated, content: [{ type: "text", text: shown }, ...exit] }
      }
      const text = [...before, ...results.flatMap(result => [result.block, result.context])].filter(Boolean).join("\n\n")
      if (!text) return
      const content = typeof event.result.content === "string" ? [{ type: "text", text: event.result.content }] : event.result.content ?? []
      event.result = { ...event.result, content: [...content, { type: "text", text }] }
    })
  },
})
