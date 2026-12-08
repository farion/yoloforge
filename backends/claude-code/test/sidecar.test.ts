// End-to-end over HTTP with a scripted SDK query: no model, no network beyond loopback.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import type { HookInput, Options, SDKMessage, SDKUserMessage } from "@anthropic-ai/claude-agent-sdk";
import { Sessions, type QueryFn } from "../src/sessions.ts";
import { createServer } from "../src/server.ts";
import type { JsonObject } from "../src/transcript.ts";

const TOKEN = "test-token";
const SESSION = "ses_factory_0123456789abcdef0123456789abcdef";
const msg = (value: object): SDKMessage => value as unknown as SDKMessage;

async function decision(options: Options, tool: string, input: Record<string, unknown>, id: string): Promise<string> {
  const hook = options.hooks?.PreToolUse?.[0]?.hooks[0];
  assert.ok(hook, "PreToolUse hook missing");
  const input_ = { hook_event_name: "PreToolUse", tool_name: tool, tool_input: input, tool_use_id: id } as unknown as HookInput;
  const out = await hook(input_, id, { signal: new AbortController().signal }) as { hookSpecificOutput?: { permissionDecision?: string } };
  const effect = out.hookSpecificOutput?.permissionDecision ?? "missing";
  if (effect !== "ask") return effect;
  const result = await options.canUseTool?.(tool, input, { signal: new AbortController().signal, toolUseID: id } as Parameters<NonNullable<Options["canUseTool"]>>[2]);
  return result?.behavior ?? "missing";
}

/** One scripted turn per prompt: a gated Bash call, a blocked push, the handoff tool, a final answer. */
const scripted: QueryFn = ({ prompt, options }) => {
  async function* run(): AsyncGenerator<SDKMessage> {
    for await (const user of prompt as AsyncIterable<SDKUserMessage>) {
      void user;
      yield msg({ type: "system", subtype: "init", session_id: "s" });
      const bash = await decision(options, "Bash", { command: "cargo test" }, "toolu_bash");
      yield msg({ type: "assistant", parent_tool_use_id: null, message: { id: "api_1", model: "claude-test", usage: { input_tokens: 3, output_tokens: 2 },
        content: [{ type: "tool_use", id: "toolu_bash", name: "Bash", input: { command: "cargo test" } }] } });
      yield msg({ type: "user", parent_tool_use_id: null, message: { role: "user", content: [{ type: "tool_result", tool_use_id: "toolu_bash", content: `bash:${bash}`, is_error: bash !== "allow" }] } });
      const push = await decision(options, "Bash", { command: "git push origin HEAD" }, "toolu_push");
      yield msg({ type: "user", parent_tool_use_id: null, message: { role: "user", content: [{ type: "tool_result", tool_use_id: "toolu_push", content: `push:${push}`, is_error: true }] } });
      if (options.mcpServers?.factory) {
        const handoff = await decision(options, "mcp__factory__factory_handoff", {}, "toolu_handoff");
        yield msg({ type: "assistant", parent_tool_use_id: null, message: { id: "api_2", model: "claude-test",
          content: [{ type: "tool_use", id: "toolu_handoff", name: "mcp__factory__factory_handoff", input: {} }] } });
        yield msg({ type: "user", parent_tool_use_id: null, message: { role: "user", content: [{ type: "tool_result", tool_use_id: "toolu_handoff", content: `handoff:${handoff}` }] } });
      }
      yield msg({ type: "assistant", parent_tool_use_id: null, message: { id: "api_3", model: "claude-test", content: [{ type: "text", text: "Fertig." }] } });
      yield msg({ type: "result", subtype: "success", is_error: false, total_cost_usd: 0.02 });
    }
  }
  return Object.assign(run(), { interrupt: async () => undefined });
};

async function until<T>(read: () => Promise<T | undefined>): Promise<T> {
  for (let i = 0; i < 200; i += 1) {
    const value = await read();
    if (value !== undefined) return value;
    await new Promise((r) => setTimeout(r, 10));
  }
  throw new Error("timeout");
}

test("sidecar flow: session, prompt, Runner-decided permission, blocked push, handoff, restart", async (t) => {
  const state = fs.mkdtempSync(path.join(os.tmpdir(), "cc-state-"));
  const worktree = fs.mkdtempSync(path.join(os.tmpdir(), "cc-work-"));
  execFileSync("git", ["init", "-q", "-b", "factory/stream", worktree]);
  const removed: string[] = [];
  const server = createServer(new Sessions(state, scripted, {}, undefined, async (claudeId) => { removed.push(claudeId); }), TOKEN, { backend: "claude-code", version: "t", sdk_version: "t", capabilities: [] });
  await new Promise<void>((r) => server.listen(0, "127.0.0.1", r));
  t.after(() => server.close());
  const port = (server.address() as { port: number }).port;
  const call = async (method: string, route: string, body?: object) => {
    const res = await fetch(`http://127.0.0.1:${port}${route}`, { method, body: body && JSON.stringify(body),
      headers: { authorization: `Bearer ${TOKEN}`, "x-agent-backend-protocol": "1" } });
    return { status: res.status, json: await res.json() as { data: JsonObject & JsonObject[]; cursor?: JsonObject } };
  };

  assert.equal((await fetch(`http://127.0.0.1:${port}/v1/info`)).status, 401);
  const foreignHost = await new Promise<number>((resolve) => http.get({ host: "127.0.0.1", port, path: "/v1/info",
    headers: { host: "evil.example", authorization: `Bearer ${TOKEN}`, "x-agent-backend-protocol": "1" } }, (r) => { r.resume(); resolve(r.statusCode ?? 0); }));
  assert.equal(foreignHost, 403);

  const rules = [{ action: "factory_handoff", resource: "*", effect: "ask" }];
  const spec = { id: SESSION, directory: worktree, command: "cmd-1", provider: "factory-anthropic", model: "claude-test", permissions: rules, direct: false };
  assert.equal((await call("POST", "/v1/sessions", spec)).json.data.id, SESSION);
  assert.equal((await call("POST", "/v1/sessions", spec)).status, 200);
  assert.equal((await call("POST", "/v1/sessions", { ...spec, model: "other" })).status, 409);
  assert.deepEqual((await call("GET", `/v1/sessions/${SESSION}`)).json.data.permissions, rules);

  const prompt = { id: "msg_factory_1", text: "Implementiere X", delivery: "steer", metadata: null };
  assert.equal((await call("POST", `/v1/sessions/${SESSION}/prompts`, prompt)).json.data.text, "Implementiere X");
  assert.equal((await call("POST", `/v1/sessions/${SESSION}/prompts`, prompt)).status, 200);
  assert.equal((await call("POST", `/v1/sessions/${SESSION}/prompts`, { ...prompt, text: "anders" })).status, 409);
  assert.equal((await call("POST", `/v1/sessions/${SESSION}/prompts`, { ...prompt, id: "msg_q", delivery: "queue" })).status, 400);

  const bash = await until(async () => (await call("GET", `/v1/sessions/${SESSION}/requests?kind=permission`)).json.data[0]);
  assert.equal(bash.action, "bash");
  assert.deepEqual(bash.resources, ["cargo test"]);
  assert.ok((await call("GET", "/v1/active")).json.data[SESSION]);
  assert.equal((await call("POST", `/v1/sessions/${SESSION}/requests/${bash.id}/reply`, { decision: "maybe" })).status, 400);
  assert.equal((await call("POST", `/v1/sessions/${SESSION}/requests/${bash.id}/reply`, { decision: "once" })).status, 200);

  const handoff = await until(async () => (await call("GET", `/v1/sessions/${SESSION}/requests?kind=permission`)).json.data[0]);
  assert.equal(handoff.action, "factory_handoff");
  assert.deepEqual(handoff.metadata, { factory_handoff: {} });
  assert.deepEqual(handoff.resources, ["toolu_handoff"]);
  await call("POST", `/v1/sessions/${SESSION}/requests/${handoff.id}/reply`, { decision: "once" });

  const session = await until(async () => {
    const s = (await call("GET", `/v1/sessions/${SESSION}`)).json.data;
    return s.outcome ? s : undefined;
  });
  assert.equal(session.outcome, "succeeded");
  const user = (await call("GET", `/v1/sessions/${SESSION}/messages/msg_factory_1`)).json.data;
  assert.equal(user.type, "user");
  const latest = (await call("GET", `/v1/sessions/${SESSION}/messages?type=assistant&order=desc&limit=1`)).json.data[0];
  assert.equal(latest.finish, "stop");
  assert.ok(typeof (latest.time as JsonObject).completed === "number");
  const all = JSON.stringify((await call("GET", `/v1/sessions/${SESSION}/messages?limit=64`)).json.data);
  assert.match(all, /bash:allow/);
  assert.match(all, /push:deny/);
  assert.match(all, /handoff:allow/);
  assert.deepEqual((await call("GET", "/v1/active")).json.data, {});

  const reloaded = new Sessions(state, scripted, {});
  assert.equal(reloaded.session(SESSION)?.outcome, "succeeded");
  assert.equal(reloaded.message(SESSION, "msg_factory_1")?.text, "Implementiere X");
  assert.equal(fs.statSync(path.join(state, "sessions", `${SESSION}.json`)).mode & 0o077, 0);

  const archived = (await call("POST", `/v1/sessions/${SESSION}/archive`, { archived: true })).json.data;
  assert.equal(typeof (archived.time as JsonObject).archived, "number");
  assert.equal((await call("POST", `/v1/sessions/${SESSION}/archive`, { archived: "ja" })).status, 400);
  assert.equal((await call("DELETE", `/v1/sessions/${SESSION}`)).status, 200);
  assert.deepEqual(removed, ["01234567-89ab-cdef-0123-456789abcdef"]);
  assert.equal((await call("GET", `/v1/sessions/${SESSION}`)).status, 404);
  assert.equal(fs.existsSync(path.join(state, "sessions", `${SESSION}.json`)), false);

  const auto = "ses_factory_fedcba9876543210fedcba9876543210";
  const baseline = [{ action: "bash", resource: "*", effect: "allow" }];
  await call("POST", "/v1/sessions", { ...spec, id: auto, permissions: null, baseline });
  assert.equal((await call("POST", "/v1/sessions", { ...spec, id: auto, permissions: null })).status, 409);
  await call("POST", `/v1/sessions/${auto}/prompts`, prompt);
  await until(async () => (await call("GET", `/v1/sessions/${auto}`)).json.data.outcome);
  const autoAll = JSON.stringify((await call("GET", `/v1/sessions/${auto}/messages?limit=64`)).json.data);
  assert.match(autoAll, /bash:allow/);
  assert.match(autoAll, /push:deny/);
  assert.equal((await call("GET", `/v1/sessions/${auto}`)).json.data.permissions, null);
});

test("the real SDK pulls the first prompt inside query(): the input stream must already work then", async () => {
  const state = fs.mkdtempSync(path.join(os.tmpdir(), "cc-state-"));
  const worktree = fs.mkdtempSync(path.join(os.tmpdir(), "cc-work-"));
  execFileSync("git", ["init", "-q", "-b", "factory/stream", worktree]);
  const eager: QueryFn = ({ prompt }) => {
    const first = (prompt as AsyncIterable<SDKUserMessage>)[Symbol.asyncIterator]().next();
    async function* run(): AsyncGenerator<SDKMessage> {
      assert.equal((await first).done, false);
      yield msg({ type: "result", subtype: "success", is_error: false });
    }
    return Object.assign(run(), { interrupt: async () => undefined });
  };
  const sessions = new Sessions(state, eager, {});
  sessions.create({ id: SESSION, directory: worktree, command: "cmd-1", provider: "claude-code", model: "haiku", permissions: null, direct: false });
  sessions.prompt(SESSION, { id: "msg_factory_1", text: "Titel?" });
  await until(async () => sessions.session(SESSION)?.outcome ?? undefined);
  assert.equal(sessions.session(SESSION)?.outcome, "succeeded");
  const time = sessions.session(SESSION)?.time as JsonObject;
  assert.ok(typeof time.idle === "number" && time.idle >= (time.created as number), "the Factory merger detects the turn end by time.idle");
});

function gatedSessions(): { sessions: Sessions; turns: string[][]; release: () => void } {
  const state = fs.mkdtempSync(path.join(os.tmpdir(), "cc-state-"));
  const worktree = fs.mkdtempSync(path.join(os.tmpdir(), "cc-work-"));
  execFileSync("git", ["init", "-q", "-b", "factory/stream", worktree]);
  let release: () => void = () => undefined;
  const gate = new Promise<void>((resolve) => { release = resolve; });
  const turns: string[][] = [];
  const gated: QueryFn = ({ prompt }) => {
    async function* run(): AsyncGenerator<SDKMessage> {
      const texts: string[] = [];
      turns.push(texts);
      for await (const user of prompt as AsyncIterable<SDKUserMessage>) {
        texts.push(JSON.stringify(user.message.content));
        if (turns.length === 1) await gate;
        yield msg({ type: "result", subtype: "success", is_error: false });
      }
    }
    return Object.assign(run(), { interrupt: async () => undefined });
  };
  const sessions = new Sessions(state, gated, {});
  sessions.create({ id: SESSION, directory: worktree, command: "cmd-1", provider: "claude-code", model: "haiku", permissions: null, direct: false });
  return { sessions, turns, release };
}

test("prompts that arrive during a turn each get their own turn; idle never covers a waiting prompt", async () => {
  const { sessions, turns, release } = gatedSessions();
  sessions.prompt(SESSION, { id: "msg_factory_1", text: "erster" });
  await until(async () => turns.length === 1 || undefined);
  sessions.prompt(SESSION, { id: "msg_factory_2", text: "zweiter" });
  sessions.prompt(SESSION, { id: "msg_factory_3", text: "dritter" });
  release();
  for (let i = 0; ; i += 1) {
    assert.ok(i < 1000, "timeout");
    await new Promise((r) => setTimeout(r, 2));
    const time = sessions.session(SESSION)?.time as JsonObject;
    if (time.idle !== undefined && sessions.inbox(SESSION).length > 0) assert.ok(sessions.activeSessions()[SESSION], "idle with waiting prompts must stay active");
    if (turns.length === 3 && !sessions.activeSessions()[SESSION]) break;
  }
  assert.deepEqual(turns.map((t) => t.length), [1, 1, 1]);
  assert.match(turns[2][0], /dritter/);
  assert.equal(sessions.session(SESSION)?.outcome, "succeeded");
});

test("an interrupt drops prompts waiting behind the running turn", async () => {
  const { sessions, turns, release } = gatedSessions();
  sessions.prompt(SESSION, { id: "msg_factory_1", text: "erster" });
  await until(async () => turns.length === 1 || undefined);
  sessions.prompt(SESSION, { id: "msg_factory_2", text: "zweiter" });
  await sessions.interrupt(SESSION);
  release();
  await until(async () => !sessions.activeSessions()[SESSION] || undefined);
  await new Promise((r) => setTimeout(r, 50));
  assert.equal(turns.length, 1);
  assert.equal(sessions.session(SESSION)?.outcome, "interrupted");
  assert.equal(sessions.inbox(SESSION).length, 0);
});
