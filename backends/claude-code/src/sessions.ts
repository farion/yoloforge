// Durable sessions on top of the Claude Agent SDK. Factory IDs are kept; prompts
// are idempotent by ID; tool decisions go through the policy and the Runner.
import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { createSdkMcpServer, deleteSession, tool } from "@anthropic-ai/claude-agent-sdk";
import type { HookCallback, Options, SDKMessage, SDKUserMessage } from "@anthropic-ai/claude-agent-sdk";
import { decide, actionOf, resourceOf, isValidRule, HANDOFF_ACTION, type Rule } from "./policy.ts";
import { Requests, type Outcome } from "./requests.ts";
import { Transcript, plain, type Json, type JsonObject } from "./transcript.ts";

export type LiveQuery = AsyncIterable<SDKMessage> & { interrupt(): Promise<unknown> };
export type QueryFn = (params: { prompt: AsyncIterable<SDKUserMessage>; options: Options }) => LiveQuery;

export class HttpError extends Error {
  readonly status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

const SAFE_ID = /^[A-Za-z0-9_]{1,199}$/;
const IMAGE_TYPES = new Set(["image/png", "image/jpeg", "image/gif", "image/webp"]);
const TOOL_NAMES = fs.readFileSync(new URL("../../../prompts/shared/claude-code-tools.md", import.meta.url), "utf8").trimEnd();
const HANDOFF_DESCRIPTION = fs.readFileSync(new URL("../../../prompts/shared/factory-handoff-tool.md", import.meta.url), "utf8").trimEnd();
const HANDOFF_RESULT = "The Factory saved the handoff request for this Intent. Report actual changes and tests and end the turn. Review starts only after the Runner confirms the completed review snapshot. Nothing has been merged, released or deployed by this tool.";

type Image = { mime: string; data: string };
type Prompt = { id: string; text: string; metadata: Json; images: Image[]; uuid: string };
type Meta = {
  id: string; claudeId: string; directory: string; root: string; branch: string | null; command: string;
  provider: string; model: string; permissions: Json; direct: boolean; created: number; started: boolean;
  running: boolean; outcome: string | null; spec: string; baseline?: Rule[]; archived?: number | null; idle?: number;
};
export type RemoveTranscript = (claudeId: string, directory: string) => Promise<void>;
type Stored = { meta: Meta; prompts: Record<string, string>; inbox: Prompt[]; messages: JsonObject[] };
type Live = { query: LiveQuery; close: () => void; interrupted: boolean; closing: boolean; pulled: number };

export function claudeSessionId(id: string): string {
  const hex = /([0-9a-f]{32})$/.exec(id)?.[1];
  if (!hex) return randomUUID();
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

function str(value: unknown, name: string): string {
  if (typeof value !== "string" || value === "") throw new HttpError(400, `${name} fehlt`);
  return value;
}

function currentBranch(directory: string): string | null {
  try {
    return execFileSync("git", ["-C", directory, "symbolic-ref", "--quiet", "--short", "HEAD"], { encoding: "utf8" }).trim() || null;
  } catch {
    return null;
  }
}

function writePrivate(file: string, data: string): void {
  const tmp = `${file}.${process.pid}.tmp`;
  fs.writeFileSync(tmp, data, { mode: 0o600 });
  fs.renameSync(tmp, file);
}

export class Sessions {
  readonly requests = new Requests();
  private stored = new Map<string, Stored>();
  private transcripts = new Map<string, Transcript>();
  private live = new Map<string, Live>();
  private startFailures = new Map<string, number>();
  private readonly dir: string;
  private readonly queryFn: QueryFn;
  private readonly env: Record<string, string>;
  private readonly claudePath: string | undefined;
  private readonly removeTranscript: RemoveTranscript;

  constructor(stateDir: string, queryFn: QueryFn, env: Record<string, string>, claudePath?: string,
    removeTranscript: RemoveTranscript = (claudeId, dir) => deleteSession(claudeId, { dir })) {
    this.dir = path.join(stateDir, "sessions");
    this.queryFn = queryFn;
    this.env = env;
    this.claudePath = claudePath;
    this.removeTranscript = removeTranscript;
    fs.mkdirSync(this.dir, { recursive: true, mode: 0o700 });
    this.load();
  }

  create(body: Record<string, unknown>): string {
    const id = str(body.id, "id");
    if (!SAFE_ID.test(id)) throw new HttpError(400, "Ungültige Session-ID");
    const spec = JSON.stringify([body.id, body.directory, body.command, body.provider, body.model, body.permissions ?? null, body.direct === true, body.baseline ?? []]);
    const existing = this.stored.get(id);
    if (existing) {
      if (existing.meta.spec !== spec) throw new HttpError(409, "Session existiert mit anderer Konfiguration");
      return id;
    }
    const directory = str(body.directory, "directory");
    if (!path.isAbsolute(directory) || !fs.statSync(directory, { throwIfNoEntry: false })?.isDirectory()) {
      throw new HttpError(400, "directory muss ein vorhandener absoluter Ordner sein");
    }
    const permissions = (body.permissions ?? null) as Json;
    if (permissions !== null && !(Array.isArray(permissions) && permissions.every(isValidRule))) throw new HttpError(400, "Ungültige permissions");
    const baseline = body.baseline ?? [];
    if (!(Array.isArray(baseline) && baseline.every(isValidRule))) throw new HttpError(400, "Ungültige baseline");
    const root = fs.realpathSync(directory);
    const meta: Meta = {
      id, claudeId: claudeSessionId(id), directory, root, branch: currentBranch(root), command: str(body.command, "command"),
      provider: str(body.provider, "provider"), model: str(body.model, "model"), permissions, direct: body.direct === true,
      created: Date.now(), started: false, running: false, outcome: null, spec, baseline: baseline as Rule[], archived: null,
    };
    this.stored.set(id, { meta, prompts: {}, inbox: [], messages: [] });
    this.transcripts.set(id, new Transcript(id));
    this.save(id);
    return id;
  }

  session(id: string): JsonObject | null {
    const meta = this.stored.get(id)?.meta;
    if (!meta) return null;
    const metadata: JsonObject = { factory_command: meta.command };
    if (meta.direct) metadata.factory_direct = true;
    const session: JsonObject = { id, location: { directory: meta.directory }, model: { providerID: meta.provider, id: meta.model },
      metadata, permissions: meta.permissions, time: { created: meta.created } };
    if (meta.outcome !== null) session.outcome = meta.outcome;
    if (meta.archived) (session.time as JsonObject).archived = meta.archived;
    if (meta.idle && !meta.running) (session.time as JsonObject).idle = meta.idle;
    return session;
  }

  archive(id: string, archived: unknown): JsonObject {
    if (typeof archived !== "boolean") throw new HttpError(400, "archived muss true oder false sein");
    const meta = this.require(id).meta;
    meta.archived = archived ? (meta.archived || Date.now()) : null;
    this.save(id);
    return this.session(id) as JsonObject;
  }

  /** Only idle sessions; the Claude transcript goes first so a failure leaves the session retryable. */
  async delete(id: string): Promise<void> {
    const stored = this.require(id);
    if (stored.meta.running || stored.inbox.length > 0 || this.requests.hasPending(id) || this.live.has(id)) {
      throw new HttpError(409, "Session ist aktiv und kann nicht gelöscht werden");
    }
    if (stored.meta.started) {
      try {
        await this.removeTranscript(stored.meta.claudeId, stored.meta.root);
      } catch (error) {
        if (!/not found/i.test(error instanceof Error ? error.message : String(error))) throw error;
      }
    }
    fs.rmSync(path.join(this.dir, `${id}.json`), { force: true });
    this.stored.delete(id);
    this.transcripts.delete(id);
    this.startFailures.delete(id);
  }

  activeSessions(): JsonObject {
    const result: JsonObject = {};
    for (const [id, stored] of this.stored) if (stored.meta.running || stored.inbox.length > 0 || this.requests.hasPending(id)) result[id] = true;
    return result;
  }

  prompt(id: string, body: Record<string, unknown>): JsonObject {
    const stored = this.require(id);
    const promptId = str(body.id, "id");
    if (!SAFE_ID.test(promptId)) throw new HttpError(400, "Ungültige Prompt-ID");
    if (typeof body.text !== "string") throw new HttpError(400, "text fehlt");
    if ((body.delivery ?? "steer") !== "steer") throw new HttpError(400, "Nur delivery=steer wird unterstützt (keine Prompt-Warteschlange)");
    const images = parseImages(body.images);
    const metadata = (body.metadata ?? null) as Json;
    const fingerprint = createHash("sha256").update(JSON.stringify([body.text, metadata, images])).digest("hex");
    const known = stored.prompts[promptId];
    if (known !== undefined) {
      if (known !== fingerprint) throw new HttpError(409, "Prompt-ID mit anderer Payload");
      return { id: promptId, text: body.text };
    }
    stored.prompts[promptId] = fingerprint;
    const prompt: Prompt = { id: promptId, text: body.text, metadata, images, uuid: randomUUID() };
    stored.inbox.push(prompt);
    this.save(id);
    this.deliver(id);
    return { id: promptId, text: body.text };
  }

  inbox(id: string): JsonObject[] {
    return this.require(id).inbox.map((p) => ({ id: p.id, type: "user", delivery: "steer", payload: { text: p.text, metadata: p.metadata } }));
  }

  messages(id: string, query: URLSearchParams): JsonObject {
    let list = this.require(id).messages;
    const type = query.get("type");
    if (type) list = list.filter((m) => m.type === type);
    const limit = Math.min(Math.max(Number(query.get("limit") ?? 16) || 16, 1), 64);
    const offset = Number(query.get("cursor") ?? 0) || 0;
    const ordered = query.get("order") === "desc" ? [...list].reverse() : list;
    const page = ordered.slice(offset, offset + limit);
    const next = offset + limit < ordered.length ? String(offset + limit) : null;
    return { data: page, cursor: { next } };
  }

  message(id: string, messageId: string): JsonObject | null {
    return this.require(id).messages.find((m) => m.id === messageId) ?? null;
  }

  async interrupt(id: string): Promise<void> {
    const stored = this.require(id);
    const live = this.live.get(id);
    this.requests.cancel(id, "Die Factory hat den Turn unterbrochen.");
    // Waiting prompts would otherwise start a new turn right after the interrupted one.
    if (stored.inbox.length > 0) {
      const now = Date.now();
      const t = this.transcript(id);
      for (const prompt of stored.inbox) t.addUser(prompt.id, prompt.text, now, prompt.metadata);
      t.addSynthetic("Die Factory hat unterbrochen; dieser Prompt wurde nicht ausgeführt.", now);
      stored.inbox = [];
      if (!stored.meta.running) {
        stored.meta.outcome = "interrupted";
        stored.meta.idle = now;
      }
      this.save(id);
    }
    if (!live) return;
    live.interrupted = true;
    await live.query.interrupt();
  }

  require(id: string): Stored {
    const stored = this.stored.get(id);
    if (!stored) throw new HttpError(404, "Session unbekannt");
    return stored;
  }

  /** One prompt per query: the SDK pulls its input eagerly, so a second prompt in the same query
   * would be taken before time.idle of the first turn. Later prompts wait in the inbox. */
  private deliver(id: string): void {
    if (!this.live.has(id)) this.start(id, this.require(id).inbox[0]);
  }

  private start(id: string, first: Prompt | undefined): void {
    if (!first) return;
    const queue: Prompt[] = [first];
    let wake: (() => void) | null = null;
    let closed = false;
    let pulled = 0;
    const self = this;
    async function* input(): AsyncGenerator<SDKUserMessage> {
      for (;;) {
        const next = queue.shift();
        if (next) {
          pulled += 1;
          yield self.pulled(id, next);
          continue;
        }
        if (closed) return;
        await new Promise<void>((resolve) => { wake = resolve; });
        wake = null;
      }
    }
    let live: Live;
    let query: LiveQuery;
    try {
      query = this.queryFn({ prompt: input(), options: this.options(id) });
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      console.error(`agent-backend: Start von Claude Code fehlgeschlagen: ${message}`);
      if (pulled > 0) this.fail(id, `Claude Code konnte nicht gestartet werden: ${message}`);
      this.restartPending(id, pulled);
      return;
    }
    live = {
      query, interrupted: false, closing: false,
      get pulled() { return pulled; },
      close: () => { live.closing = true; closed = true; wake?.(); },
    };
    this.live.set(id, live);
    void this.consume(id, live);
  }

  private pulled(id: string, prompt: Prompt): SDKUserMessage {
    const stored = this.require(id);
    stored.inbox = stored.inbox.filter((p) => p.id !== prompt.id);
    stored.meta.running = true;
    stored.meta.outcome = null;
    this.startFailures.delete(id);
    this.transcript(id).addUser(prompt.id, prompt.text, Date.now(), prompt.metadata);
    this.save(id);
    const content = [{ type: "text" as const, text: prompt.text }, ...prompt.images.map((i) => ({
      type: "image" as const, source: { type: "base64" as const, media_type: i.mime as "image/png", data: i.data } }))];
    return { type: "user", message: { role: "user", content }, parent_tool_use_id: null, uuid: prompt.uuid as `${string}-${string}-${string}-${string}-${string}` };
  }

  private async consume(id: string, live: Live): Promise<void> {
    try {
      for await (const message of live.query) {
        this.apply(id, message, live);
        if (message.type === "result") live.close();
      }
    } catch (error) {
      console.error(`agent-backend: ${id}:`, error);
      this.fail(id, `Claude-Code-Ausführung abgebrochen: ${error instanceof Error ? error.message : String(error)}`);
    } finally {
      this.live.delete(id);
      this.requests.cancel(id, "Die Claude-Code-Ausführung wurde beendet.");
      const stored = this.require(id);
      if (stored.meta.running) this.fail(id, "Claude-Code-Ausführung endete ohne Ergebnis.");
      this.restartPending(id, live.pulled);
    }
  }

  /** Admitted prompts are never dropped silently: retry, then report them as failed. */
  private restartPending(id: string, pulled: number): void {
    const stored = this.require(id);
    if (stored.inbox.length === 0) return;
    const failures = pulled > 0 ? 0 : (this.startFailures.get(id) ?? 0) + 1;
    this.startFailures.set(id, failures);
    if (failures < 3) {
      setTimeout(() => { if (!this.live.has(id)) this.start(id, stored.inbox[0]); }, failures * 2000).unref();
      return;
    }
    this.startFailures.delete(id);
    const now = Date.now();
    for (const prompt of stored.inbox) this.transcript(id).addUser(prompt.id, prompt.text, now, prompt.metadata);
    stored.inbox = [];
    stored.meta.running = true;
    this.fail(id, "Claude Code konnte nicht gestartet werden (Installation und Anmeldung prüfen); der Prompt wurde nicht ausgeführt.");
  }

  private apply(id: string, message: SDKMessage, live: Live): void {
    const stored = this.require(id);
    const t = this.transcript(id);
    const now = Date.now();
    if (!stored.meta.started && "session_id" in message) {
      stored.meta.started = true;
      this.save(id);
    }
    if (message.type === "assistant") {
      const m = message.message;
      t.assistant(m.id, m.model, stored.meta.provider, m.content as unknown as { type: string }[], m.usage, message.parent_tool_use_id, now);
    } else if (message.type === "user") {
      this.applyUser(t, message, now);
    } else if (message.type === "system" && message.subtype === "compact_boundary") {
      t.addCompaction(message.compact_metadata.trigger, now);
    } else if (message.type === "result") {
      const success = message.subtype === "success" && !message.is_error && !live.interrupted;
      const error = success ? null : live.interrupted ? "Unterbrochen" : `Claude Code: ${message.subtype}`;
      t.finish(success, now, message.total_cost_usd, error);
      stored.meta.running = false;
      stored.meta.outcome = live.interrupted ? "interrupted" : success ? "succeeded" : "failed";
      stored.meta.idle = now;
      live.interrupted = false;
    } else {
      return;
    }
    this.save(id);
  }

  private applyUser(t: Transcript, message: Extract<SDKMessage, { type: "user" }>, now: number): void {
    const content = message.message.content;
    if (typeof content === "string") {
      if (message.isSynthetic) t.addSynthetic(content, now);
      return;
    }
    for (const block of content) {
      if (block.type === "tool_result") t.toolResult(block.tool_use_id, block.content, block.is_error === true, now);
      else if (message.isSynthetic || message.parent_tool_use_id !== null) t.addSynthetic(plain(block.type, block).text as string, now);
    }
  }

  private fail(id: string, text: string): void {
    const stored = this.require(id);
    const t = this.transcript(id);
    t.addSynthetic(text, Date.now());
    if (stored.meta.running) t.finish(false, Date.now(), null, text);
    stored.meta.running = false;
    stored.meta.outcome = "failed";
    stored.meta.idle = Date.now();
    this.save(id);
  }

  private options(id: string): Options {
    const meta = this.require(id).meta;
    const own = Array.isArray(meta.permissions) ? meta.permissions as Rule[] : [];
    const rules = [...(meta.baseline ?? []), ...own];
    const handoff = !meta.direct && rules.some((r) => r.action === HANDOFF_ACTION && r.resource === "*" && r.effect === "ask");
    const preToolUse: HookCallback = async (input) => {
      if (input.hook_event_name !== "PreToolUse") return {};
      const toolInput = (input.tool_input ?? {}) as Record<string, unknown>;
      const decision = decide({ rules, root: meta.root, branch: meta.branch, tool: input.tool_name, input: toolInput });
      return { hookSpecificOutput: { hookEventName: "PreToolUse", permissionDecision: decision.effect, permissionDecisionReason: decision.reason } };
    };
    return {
      cwd: meta.root, model: meta.model, settingSources: [], permissionMode: "default", env: this.env,
      systemPrompt: { type: "preset", preset: "claude_code", append: TOOL_NAMES },
      pathToClaudeCodeExecutable: this.claudePath,
      stderr: (data) => process.stderr.write(`claude-code[${id}]: ${data}`),
      hooks: { PreToolUse: [{ hooks: [preToolUse] }] },
      canUseTool: async (toolName, input, { toolUseID }) => toPermission(await this.ask(id, toolName, input, toolUseID), input),
      mcpServers: handoff ? { factory: createSdkMcpServer({ name: "factory", version: "1", tools: [
        tool(HANDOFF_ACTION, HANDOFF_DESCRIPTION, {}, async () => ({ content: [{ type: "text", text: HANDOFF_RESULT }] })),
      ] }) } : {},
      ...(meta.started ? { resume: meta.claudeId } : { sessionId: meta.claudeId }),
    };
  }

  private ask(id: string, toolName: string, input: Record<string, unknown>, toolUseId: string): Promise<Outcome> {
    const messageId = this.transcript(id).openMessageId ?? "";
    if (toolName === "AskUserQuestion") return this.requests.form(id, input, toolUseId, messageId);
    const summary = `${toolName}: ${JSON.stringify(input)}`.slice(0, 4000);
    return this.requests.permission(id, actionOf(toolName), resourceOf(toolName, input), toolUseId, messageId, summary);
  }

  private transcript(id: string): Transcript {
    let t = this.transcripts.get(id);
    if (!t) {
      t = new Transcript(id, this.require(id).messages);
      this.transcripts.set(id, t);
    }
    return t;
  }

  // shortcut: rewrites the whole session file per change; fine for typical session sizes, switch to an append log if files grow large.
  private save(id: string): void {
    const stored = this.require(id);
    stored.messages = this.transcript(id).messages;
    writePrivate(path.join(this.dir, `${id}.json`), JSON.stringify(stored));
  }

  private load(): void {
    for (const name of fs.readdirSync(this.dir).filter((n) => n.endsWith(".json"))) {
      const stored = JSON.parse(fs.readFileSync(path.join(this.dir, name), "utf8")) as Stored;
      const id = stored.meta.id;
      this.stored.set(id, stored);
      if (stored.meta.running) {
        this.fail(id, "Der Sidecar wurde während eines laufenden Turns beendet; der Turn ist abgebrochen.");
      }
      this.start(id, stored.inbox[0]);
    }
  }
}

function parseImages(value: unknown): Image[] {
  if (value === undefined || value === null) return [];
  if (!Array.isArray(value)) throw new HttpError(400, "images muss ein Array sein");
  return value.map((item) => {
    const image = item as { mime?: unknown; data?: unknown };
    if (typeof image.mime !== "string" || !IMAGE_TYPES.has(image.mime) || typeof image.data !== "string") {
      throw new HttpError(400, "Bild benötigt mime (png/jpeg/gif/webp) und Base64-data");
    }
    return { mime: image.mime, data: image.data };
  });
}

function toPermission(outcome: Outcome, input: Record<string, unknown>) {
  if (outcome.behavior === "deny") return { behavior: "deny" as const, message: outcome.message };
  return { behavior: "allow" as const, updatedInput: outcome.answers ? { ...input, answers: outcome.answers } : input };
}
