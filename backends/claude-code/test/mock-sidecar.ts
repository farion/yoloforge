// Real sidecar server and session handling with a scripted model instead of Claude Code.
// Used by crates/factory-agent-backend/tests/claude_code_smoke.rs; never needs a model or network.
import fs from "node:fs";
import path from "node:path";
import { parseArgs } from "node:util";
import { randomBytes } from "node:crypto";
import type { HookInput, Options, SDKMessage, SDKUserMessage } from "@anthropic-ai/claude-agent-sdk";
import { Sessions, type QueryFn } from "../src/sessions.ts";
import { createServer, PROTOCOL } from "../src/server.ts";

const msg = (value: object): SDKMessage => value as unknown as SDKMessage;

async function decide(options: Options, tool: string, input: Record<string, unknown>, id: string): Promise<string> {
  const hook = options.hooks?.PreToolUse?.[0]?.hooks[0];
  if (!hook) return "missing";
  const event = { hook_event_name: "PreToolUse", tool_name: tool, tool_input: input, tool_use_id: id } as unknown as HookInput;
  const out = await hook(event, id, { signal: new AbortController().signal }) as { hookSpecificOutput?: { permissionDecision?: string } };
  const effect = out.hookSpecificOutput?.permissionDecision ?? "missing";
  if (effect !== "ask") return effect;
  const context = { signal: new AbortController().signal, toolUseID: id } as Parameters<NonNullable<Options["canUseTool"]>>[2];
  return (await options.canUseTool?.(tool, input, context))?.behavior ?? "missing";
}

/** Per prompt: Bash (baseline allow), WebFetch (asks the Runner), git push (denied), factory_handoff, final text. */
const scripted: QueryFn = ({ prompt, options }) => {
  async function* run(): AsyncGenerator<SDKMessage> {
    for await (const user of prompt as AsyncIterable<SDKUserMessage>) {
      void user;
      const steps: [string, Record<string, unknown>][] = [
        ["Bash", { command: "cargo test" }], ["WebFetch", { url: "https://example.com" }], ["Bash", { command: "git push origin HEAD" }],
      ];
      if (options.mcpServers?.factory) steps.push(["mcp__factory__factory_handoff", {}]);
      for (const [index, [tool, input]] of steps.entries()) {
        const id = `toolu_${index}`;
        const result = await decide(options, tool, input, id);
        yield msg({ type: "assistant", parent_tool_use_id: null, message: { id: `api_${index}`, model: "claude-mock",
          content: [{ type: "tool_use", id, name: tool, input }] } });
        yield msg({ type: "user", parent_tool_use_id: null, message: { role: "user",
          content: [{ type: "tool_result", tool_use_id: id, content: `${tool}:${result}`, is_error: result !== "allow" }] } });
      }
      yield msg({ type: "assistant", parent_tool_use_id: null, message: { id: "api_final", model: "claude-mock", content: [{ type: "text", text: "Fertig." }] } });
      yield msg({ type: "result", subtype: "success", is_error: false, total_cost_usd: 0 });
    }
  }
  return Object.assign(run(), { interrupt: async () => undefined });
};

const { values } = parseArgs({ options: { registration: { type: "string" }, state: { type: "string" } } });
if (!values.registration || !values.state) throw new Error("--registration und --state erforderlich");
const token = randomBytes(32).toString("base64url");
const server = createServer(new Sessions(values.state, scripted, {}, undefined, async () => undefined), token,
  { backend: "claude-code", version: "mock", sdk_version: "mock", capabilities: ["session_archive", "session_lifecycle"] });
server.listen(0, "127.0.0.1", () => {
  const port = (server.address() as { port: number }).port;
  const file = path.resolve(values.registration as string);
  fs.writeFileSync(`${file}.tmp`, JSON.stringify({ url: `http://127.0.0.1:${port}/`, token, protocol: PROTOCOL, pid: process.pid }), { mode: 0o600 });
  fs.renameSync(`${file}.tmp`, file);
});
process.on("SIGTERM", () => server.close(() => process.exit(0)));
