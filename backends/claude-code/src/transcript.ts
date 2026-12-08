// Projects Claude Agent SDK messages into the Factory's native archive schema
// (factory-core/src/native_archive). Anything without a fitting column becomes
// a plaintext part: nothing is dropped from the conversation.
import { HANDOFF_TOOL, HANDOFF_ACTION } from "./policy.ts";

export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };
export type JsonObject = { [key: string]: Json };
type Block = { type: string; [key: string]: unknown };

/** Claude tool → native tool name and scalar input fields the archive schema accepts. */
const TOOLS: Record<string, [string, Record<string, string>]> = {
  Read: ["read", { file_path: "filePath", offset: "offset", limit: "limit" }],
  Write: ["write", { file_path: "filePath", content: "content" }],
  Edit: ["edit", { file_path: "filePath", old_string: "oldString", new_string: "newString", replace_all: "replaceAll" }],
  Bash: ["bash", { command: "command", description: "description", timeout: "timeout", run_in_background: "background" }],
  Glob: ["glob", { pattern: "pattern", path: "path" }],
  Grep: ["grep", { pattern: "pattern", path: "path", glob: "glob" }],
  WebFetch: ["webfetch", { url: "url" }],
  WebSearch: ["websearch", { query: "query" }],
  Task: ["task", { description: "description", prompt: "prompt", subagent_type: "subagent_type", model: "model" }],
  Agent: ["task", { description: "description", prompt: "prompt", subagent_type: "subagent_type", model: "model" }],
  Skill: ["skill", { skill: "skill" }],
  [HANDOFF_TOOL]: [HANDOFF_ACTION, {}],
};

function toJson(value: unknown): Json {
  return value === undefined ? null : JSON.parse(JSON.stringify(value)) as Json;
}

export function plain(label: string, value: unknown): JsonObject {
  const body = typeof value === "string" ? value : JSON.stringify(value, null, 2);
  return { type: "text", text: `[claude-code:${label}]\n${body}` };
}

function safeId(raw: string): string {
  return raw.replace(/[^A-Za-z0-9_]/g, "_").slice(0, 150);
}

function resultText(content: unknown): string {
  if (typeof content === "string") return content;
  if (!Array.isArray(content)) return JSON.stringify(content);
  return content.map((b: Block) => (b.type === "text" && typeof b.text === "string" ? b.text : JSON.stringify(b))).join("\n");
}

type ToolRef = { part: JsonObject; unknownLabel: string | null; input: unknown };

export class Transcript {
  readonly messages: JsonObject[];
  private readonly session: string;
  private tools = new Map<string, ToolRef>();
  private open: JsonObject | null = null;
  private openApiId: string | null = null;

  constructor(session: string, messages: JsonObject[] = []) {
    this.session = session;
    this.messages = messages;
  }

  get openMessageId(): string | null {
    return this.open ? String(this.open.id) : null;
  }

  addUser(id: string, text: string, created: number, metadata?: Json): JsonObject {
    const message: JsonObject = { id, sessionID: this.session, type: "user", text, time: { created } };
    if (metadata !== undefined && metadata !== null) message.metadata = metadata;
    this.messages.push(message);
    return message;
  }

  addSynthetic(text: string, created: number): void {
    this.messages.push({ id: `msg_cc_syn_${created}_${this.messages.length}`, sessionID: this.session, type: "synthetic", text, time: { created } });
  }

  addCompaction(trigger: string, created: number): void {
    this.messages.push({ id: `msg_cc_cmp_${created}_${this.messages.length}`, sessionID: this.session, type: "compaction",
      status: "completed", reason: trigger === "manual" ? "manual" : "auto", time: { created, completed: created } });
  }

  assistant(apiId: string, model: string, provider: string, blocks: Block[], usage: unknown, subagent: string | null, now: number): void {
    if (subagent !== null) {
      this.ensureOpen(this.openApiId ?? apiId, model, provider, now);
      for (const block of blocks) this.content().push(plain(`subagent ${subagent} ${block.type}`, block));
      return;
    }
    this.ensureOpen(apiId, model, provider, now);
    for (const block of blocks) this.content().push(this.part(block, now));
    const tokens = usageTokens(usage);
    if (tokens && this.open) this.open.tokens = tokens;
  }

  toolResult(toolUseId: string, content: unknown, isError: boolean, now: number): void {
    const ref = this.tools.get(toolUseId);
    const output = resultText(content);
    if (!ref) {
      this.ensureOpen(this.openApiId ?? `orphan_${now}`, "", "", now);
      this.content().push(plain(`tool-result ${toolUseId}`, output));
      return;
    }
    if (ref.unknownLabel !== null) {
      ref.part.text = `[claude-code:tool ${ref.unknownLabel} ${isError ? "error" : "completed"}]\ninput: ${JSON.stringify(ref.input, null, 2)}\noutput:\n${output}`;
      return;
    }
    const state = ref.part.state as JsonObject;
    state.status = isError ? "error" : "completed";
    state.content = [{ type: "text", text: output }];
    if (isError) state.error = { message: output.slice(0, 4000) };
    (ref.part.time as JsonObject).completed = now;
  }

  /** Ends the turn's last assistant message. */
  finish(success: boolean, now: number, cost: number | null, error: string | null): void {
    if (!this.open) this.ensureOpen(`turn_${now}`, "", "", now);
    const open = this.open as JsonObject;
    (open.time as JsonObject).completed = now;
    open.finish = success ? "stop" : "error";
    if (cost !== null) open.cost = cost;
    if (error !== null) open.error = { type: "claude_code", message: error };
    this.open = null;
    this.openApiId = null;
  }

  private content(): JsonObject[] {
    return (this.open as JsonObject).content as JsonObject[];
  }

  private ensureOpen(apiId: string, model: string, provider: string, now: number): void {
    if (this.open && this.openApiId === apiId) return;
    if (this.open) {
      (this.open.time as JsonObject).completed = now;
      this.open.finish = "tool-calls";
    }
    this.open = { id: `msg_cc_${safeId(apiId)}`, sessionID: this.session, type: "assistant", content: [],
      model: { id: model, providerID: provider }, time: { created: now } };
    this.openApiId = apiId;
    this.messages.push(this.open);
  }

  private part(block: Block, now: number): JsonObject {
    if (block.type === "text" && typeof block.text === "string") return { type: "text", text: block.text };
    if (block.type === "thinking" && typeof block.thinking === "string") return { type: "reasoning", text: block.thinking };
    if (block.type === "tool_use" && typeof block.id === "string" && typeof block.name === "string") {
      return this.toolPart(block.id, block.name, block.input, now);
    }
    return plain(block.type, block);
  }

  private toolPart(id: string, name: string, input: unknown, now: number): JsonObject {
    const known = TOOLS[name];
    const fields = typeof input === "object" && input !== null ? input as Record<string, unknown> : {};
    const extra = known ? Object.keys(fields).filter((key) => !(key in known[1]) || typeof fields[key] === "object") : [];
    if (!known || extra.length > 0) {
      const part: JsonObject = { type: "text", text: `[claude-code:tool ${name} running]\ninput: ${JSON.stringify(input, null, 2)}` };
      this.tools.set(id, { part, unknownLabel: name, input });
      return part;
    }
    const mapped: JsonObject = {};
    for (const [from, to] of Object.entries(known[1])) if (from in fields) mapped[to] = toJson(fields[from]);
    const part: JsonObject = { type: "tool", id: safeId(id), name: known[0], time: { created: now },
      state: { status: "running", input: mapped, metadata: {} } };
    this.tools.set(id, { part, unknownLabel: null, input });
    return part;
  }
}

function usageTokens(usage: unknown): JsonObject | null {
  if (typeof usage !== "object" || usage === null) return null;
  const u = usage as Record<string, unknown>;
  const n = (key: string): number => (typeof u[key] === "number" ? u[key] as number : 0);
  return { input: n("input_tokens"), output: n("output_tokens"), reasoning: 0,
    cache: { read: n("cache_read_input_tokens"), write: n("cache_creation_input_tokens") } };
}
