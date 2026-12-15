import { Plugin } from "@opencode/plugin"
import { spawn } from "node:child_process"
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
  try { return new RegExp(matcher, "u").test(name) } catch { return false }
}

const glob = (pattern, text) => new RegExp(`^${pattern.replace(/[\\^$.+?()[\]{}|]/gu, "\\$&").replaceAll("*", ".*")}$`, "su").test(text)

// A command whose first word is certainly the program: no quotes, operators, assignments, keywords or wrappers.
const plain = /^\s*(?!(?:\S*\/)?(?:builtin|command|env|exec|nice|nohup|stdbuf|sudo|time|timeout|xargs|eval|(?:ba|z|da|k)?sh|if|then|elif|else|do|while|until|coproc|function)\s)[\w./+-]+(?:\s+[\w./:=@,+%*?[\]{}~^-]+)*\s*$/u

// Decides whether `Bash(pattern)` may apply. Skipping a guard needs certainty, so only plain commands are
// matched exactly; in all others any word may be the program, and unclear ones always match.
function bashMatches(pattern, command) {
  // A backslash before a line break joins the lines, but not in comments, heredocs or after another backslash.
  if (/\\\r?\n/u.test(command) && /[#\r]|<<|\\\\/u.test(command)) return true
  // PowerShell does not join such lines at all, so both readings count.
  return ["", "\n"].some(join => textMatches(pattern, command.replace(/\\\n/gu, join)))
}

function textMatches(pattern, text) {
  const unquoted = text.replace(/\\.|'[^']*'|"(?:\\.|[^"\\])*"/gsu, "Q")
  if (/[$`]|[<>]\(/u.test(text) || /["'\\]/u.test(unquoted)) return true
  // Quotes in comments and heredocs are plain text, so `unquoted` would be wrong.
  if (/["'\\]/u.test(text) && /(?:^|[\s;|&()])#|<</u.test(unquoted)) return true
  const prefix = pattern.replace(/:\*$/u, " *")
  const hit = part => {
    const line = part.trim().replace(/\s+/gu, " ")
    return glob(prefix, line) || prefix.endsWith(" *") && glob(prefix.slice(0, -2), line)
  }
  const separators = /&&|\|\||[;|\n]/u
  if (text.split(separators).some(hit)) return true
  const simple = text.replace(/(^|\s)\d*>{1,2}\s*(?:&\d|[\w./-]+)(?=\s|$)/gu, "$1").split(separators).filter(part => part.trim())
  if (simple.every(part => plain.test(part))) return simple.some(hit)
  if (/[{*?[]/u.test(unquoted) || hit(text)) return true
  return text.replace(/["'\\]/gu, "").split(/[;|&\n()<>]/u).some(part => {
    const words = part.trim().split(/\s+/u)
    return words.some((_, index) => hit(words.slice(index).join(" ")))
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

// Hooks get their own process group, so a timeout or the end of OpenCode also stops their children.
// shortcut: a killed (SIGKILL) OpenCode leaves a running hook behind; needs a supervisor process to fix.
const running = new Set()
function stop(child) {
  try { process.platform === "win32" ? child.kill() : process.kill(-child.pid, "SIGKILL") } catch {}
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
      settings = JSON.parse(await readFile(path.join(config, "settings.json"), "utf8").catch(error => {
        if (error.code !== "ENOENT") throw error
        return "{}"
      })) ?? {}
    } catch {
      // Failing here would only drop this plugin, and with it every guard.
      await ctx.tool.hook("execute.before", async () => {
        throw new Error(`Cannot read the Claude Code hooks in ${path.join(config, "settings.json")}. Every tool call is blocked until the file is valid JSON and the runner is restarted.`)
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
        const result = run(hook, input, env)
        if (hook.async) return void result.catch(() => {})
        const { code, stdout, stderr, truncated } = await result
        if (code === 2) return { block: stderr.trim() || "Blocked by a Claude Code hook" }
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
          block: block ? specific.permissionDecisionReason || answer.reason || answer.stopReason || "Blocked by a Claude Code hook" : undefined,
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
