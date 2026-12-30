import { execFile } from "node:child_process"
import { promisify } from "node:util"
import path from "node:path"
import { readFile } from "node:fs/promises"
import { fileURLToPath } from "node:url"

const exec = promisify(execFile)
const limits = { read: 100, grep: 25, glob: 40 }
export const guidance = "Be concise; preserve technical facts, code, paths, errors and user requirements. Search narrowly before reading; use small line ranges and explicit limits. Reuse unchanged excerpts already in context. Batch independent lookups. Avoid minified/generated files and broad Git ref/worktree listings. Run focused tests; for large suites redirect full logs outside the checkout and report counts, failures and the log path, preserving exit status. Inspect only relevant failure sections. Use bundled RTK; use rtk bypass when exact output is needed. Never repeat successful tests just to produce more evidence."

async function rewrite(command, cwd, binary, agent) {
  const args = ["hook", "opencode"]
  if (typeof agent === "string" && agent) args.push("--agent", agent)
  args.push(command)
  const { stdout } = await exec(binary, args, {
    cwd, timeout: 2000, maxBuffer: 64 * 1024, windowsHide: true,
  })
  const result = JSON.parse(stdout.trim() || "{}")
  return typeof result.command === "string" ? result.command.trim() : ""
}

export async function registerTokenSaving(ctx, { rewriteCommand = rewrite,
  caveman = () => readFile(new URL("./CAVEMAN.md", import.meta.url), "utf8"),
  skillPath = () => fileURLToPath(new URL("./CAVEMAN.md", import.meta.url)),
} = {}) {
  const binary = ctx.options?.rtk ?? process.env.FACTORY_RTK_BIN
  const budget = ctx.options?.inputBudget
  if (Number.isSafeInteger(budget) && budget > 0) {
    await ctx.model.transform(editor => {
      for (const model of editor.list()) {
        const limits = [model.limit?.input, model.limit?.context].filter(n => Number.isSafeInteger(n) && n > 0)
        if (limits.length && Math.min(...limits) > budget) model.limit.input = budget
      }
    })
  }
  const content = await caveman()
  await ctx.skill.transform(editor => editor.add({
    id: "caveman", name: "caveman",
    description: "Caveman v5.1.0: terse responses, every technical fact preserved.",
    path: skillPath(), content, autoinvoke: true,
  }))
  await ctx.shell.hook("create.before", event => {
    // Rewritten shell commands resolve the same verified binary as the plugin.
    if (!binary) return
    event.env.PATH = [path.dirname(binary), event.env.PATH ?? process.env.PATH ?? ""].join(path.delimiter)
  })
  await ctx.tool.hook("execute.before", async event => {
    const input = event.input
    if (!input || typeof input !== "object" || Array.isArray(input)) return
    // Change only omitted defaults, never explicit ranges, commands or results.
    // Native tools retain pagination/truncation notices and the complete archive.
    if (Object.hasOwn(limits, event.tool) && input.limit === undefined) input.limit = limits[event.tool]
    if (event.tool !== "shell" || typeof input.command !== "string" || !input.command) return
    // RTK's config-based judge cannot see native session permission overrides.
    // Keep compound/expanded commands unchanged; a single literal command can
    // also be checked against the actual native session rules before rewriting.
    if (/[;&|`$<>()\r\n]/u.test(input.command)) return
    // Do not unwrap env/sudo/shell launchers: the resource checked below must
    // be the literal command, not a wrapper around a separately denied command.
    if (!/^(?:git|cargo|rustc|pytest|python3?|npm|npx|pnpm|yarn|bun|go|gradle|mvn|dotnet|ruff|eslint|tsc|ls|tree|find|grep|rg|cat|head|tail|wc|docker|kubectl)\s/u.test(input.command)) return
    let command
    try {
      // The native scanner checks the final resource. A wrapper changes that
      // resource even if the literal command passed permission.assert. Leave
      // scoped shell policies entirely to OpenCode, including exact Git grants.
      const session = await ctx.session.get({ sessionID: event.sessionID })
      if (session.permissions?.some(rule =>
        (rule.action === "shell" || rule.action === "*") &&
        (rule.resource !== "*" || rule.effect !== "allow"))) return
      command = await rewriteCommand(input.command, ctx.location.directory, binary, event.agent)
    } catch {
      // Unsupported commands or rewrite errors must not block the original task.
      return
    }
    if (!command || command === input.command) return
    await ctx.permission.assert({
      sessionID: event.sessionID, agent: event.agent,
      source: { type: "tool", messageID: event.messageID, id: event.id },
      action: "shell", resources: [input.command],
    })
    input.command = command
  })
  await ctx.session.hook("context", event => {
    event.system.push({ type: "text", text: guidance })
  })
}
