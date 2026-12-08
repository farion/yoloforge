// Tool policy: the Runner's rules decide; the sidecar never grants on its own.
import path from "node:path";
import fs from "node:fs";

export type Effect = "allow" | "deny" | "ask";
export type Rule = { action: string; resource: string; effect: Effect };
export type Decision = { effect: Effect; reason: string };

export const HANDOFF_ACTION = "factory_handoff";
export const HANDOFF_TOOL = `mcp__factory__${HANDOFF_ACTION}`;

const ACTIONS: Record<string, string> = {
  Read: "read", Glob: "glob", Grep: "grep", LS: "list",
  Edit: "edit", MultiEdit: "edit", Write: "edit", NotebookEdit: "edit",
  Bash: "bash", WebFetch: "webfetch", WebSearch: "websearch",
  Task: "task", Agent: "task", TodoWrite: "todowrite",
  AskUserQuestion: "question", Skill: "skill",
};

const FILE_KEYS = ["file_path", "notebook_path", "path"];

export function actionOf(tool: string): string {
  if (tool === HANDOFF_TOOL) return HANDOFF_ACTION;
  const mcp = /^mcp__(.+?)__(.+)$/.exec(tool);
  if (mcp) return `${mcp[1]}_${mcp[2]}`;
  return ACTIONS[tool] ?? tool.toLowerCase();
}

export function resourceOf(tool: string, input: Record<string, unknown>): string {
  for (const key of ["command", ...FILE_KEYS, "pattern", "url", "query", "skill", "subagent_type"]) {
    const value = input[key];
    if (typeof value === "string") return value;
  }
  return "*";
}

function wildcard(pattern: string, value: string): boolean {
  const source = pattern.split("*").map((part) => part.replace(/[.+?^${}()|[\]\\]/g, "\\$&")).join(".*");
  return new RegExp(`^${source}$`, "s").test(value);
}

/** Last matching rule wins (same as the native OpenCode rule lists). No match: ask the Runner. */
export function evaluate(rules: readonly Rule[], action: string, resource: string): Effect {
  let effect: Effect = "ask";
  for (const rule of rules) {
    if (wildcard(rule.action, action) && wildcard(rule.resource, resource)) effect = rule.effect;
  }
  return effect;
}

export function isValidRule(value: unknown): value is Rule {
  if (typeof value !== "object" || value === null) return false;
  const rule = value as Record<string, unknown>;
  return typeof rule.action === "string" && typeof rule.resource === "string"
    && (rule.effect === "allow" || rule.effect === "deny" || rule.effect === "ask");
}

function realOrParent(target: string): string {
  let current = target;
  const rest: string[] = [];
  for (;;) {
    try {
      return path.join(fs.realpathSync(current), ...rest);
    } catch {
      const parent = path.dirname(current);
      if (parent === current) return target;
      rest.unshift(path.basename(current));
      current = parent;
    }
  }
}

/** Worktree is the only file root. `root` must already be a real path. */
export function insideWorktree(root: string, candidate: string): boolean {
  const resolved = realOrParent(path.resolve(root, candidate));
  const relative = path.relative(root, resolved);
  return relative === "" || (!relative.startsWith("..") && !path.isAbsolute(relative));
}

export function pathViolation(root: string, input: Record<string, unknown>): string | null {
  for (const key of FILE_KEYS) {
    const value = input[key];
    if (typeof value === "string" && value !== "" && !insideWorktree(root, value)) {
      return `Pfad außerhalb des Stream-Worktrees verweigert: ${value}`;
    }
  }
  return null;
}

/** A glob pattern is relative to `path`; absolute patterns or `..` segments would list files outside the worktree. */
export function globViolation(pattern: unknown): string | null {
  if (typeof pattern !== "string") return null;
  return path.isAbsolute(pattern) || pattern.startsWith("~") || pattern.split(/[\\/]/).includes("..")
    ? `Glob-Muster außerhalb des Stream-Worktrees verweigert: ${pattern}` : null;
}

const GIT_OPTIONS_WITH_VALUE = new Set(["-C", "-c", "--git-dir", "--work-tree", "--namespace", "--exec-path"]);
const BRANCH_READ_FLAGS = new Set(["-a", "-r", "-l", "-v", "-vv", "--list", "--all", "--show-current", "--contains", "--merged", "--no-merged", "--remotes", "--verbose", "--color", "--no-color"]);

function gitInvocations(command: string): string[][] {
  const calls: string[][] = [];
  for (const segment of command.split(/[;&|\n()`{}]|\$\(/)) {
    const tokens = segment.trim().split(/\s+/).map((t) => t.replace(/^['"]+|['"]+$/g, "")).filter(Boolean);
    const start = tokens.findIndex((t) => path.basename(t) === "git");
    if (start < 0) continue;
    const args = tokens.slice(start + 1);
    let i = 0;
    while (i < args.length && args[i].startsWith("-")) i += GIT_OPTIONS_WITH_VALUE.has(args[i]) ? 2 : 1;
    calls.push(args.slice(i));
  }
  return calls;
}

/**
 * Guard against accidental pushes and changes to other branches.
 * shortcut: lexical check of the Bash command; a deliberately obfuscated call
 * (aliases, scripts, eval) is not caught. Hard enforcement is containment without push credentials.
 */
export function gitViolation(command: string, branch: string | null): string | null {
  for (const [sub, ...args] of gitInvocations(command)) {
    const plain = args.filter((a) => !a.startsWith("-"));
    if (sub === "push") return "git push ist im Claude-Code-Backend gesperrt; die Factory übernimmt Integration und Veröffentlichung.";
    if (sub === "switch" && !(plain.length === 1 && plain[0] === branch && args.length === 1)) {
      return `Branch-Wechsel verweigert; nur der Stream-Branch ${branch ?? "(unbekannt)"} ist erlaubt.`;
    }
    if (sub === "checkout") {
      const files = args.includes("--");
      const stays = args.length === 1 && args[0] === branch;
      if (!files && !stays) return "git checkout ohne `--` verweigert; Dateien mit `git restore` oder `git checkout -- <pfad>` wiederherstellen.";
    }
    if (sub === "branch" && (plain.length > 0 || args.some((a) => a.startsWith("-") && !BRANCH_READ_FLAGS.has(a)))) {
      return "Änderungen an Branches sind im Claude-Code-Backend gesperrt.";
    }
    if (sub === "update-ref" || (sub === "symbolic-ref" && plain.length > 1)) {
      return "Direkte Ref-Änderungen sind im Claude-Code-Backend gesperrt.";
    }
  }
  return null;
}

export type DecideInput = { rules: readonly Rule[]; root: string; branch: string | null; tool: string; input: Record<string, unknown> };

export function decide({ rules, root, branch, tool, input }: DecideInput): Decision {
  const violation = pathViolation(root, input)
    ?? (tool === "Glob" ? globViolation(input.pattern) : null)
    ?? (tool === "Bash" && typeof input.command === "string" ? gitViolation(input.command, branch) : null);
  if (violation) return { effect: "deny", reason: violation };
  const action = actionOf(tool);
  const effect = evaluate(rules, action, resourceOf(tool, input));
  if (effect === "deny") return { effect, reason: `Von der Factory-Regel für ${action} verweigert.` };
  // A question is answered by the user, so it always goes to the Runner as a form.
  if (action === "question" || action === HANDOFF_ACTION) return { effect: "ask", reason: "Factory-Entscheidung erforderlich." };
  return { effect, reason: effect === "allow" ? `Von der Factory-Regel für ${action} erlaubt.` : "Factory-Entscheidung erforderlich." };
}
