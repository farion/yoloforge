import test from "node:test";
import assert from "node:assert/strict";
import { Transcript, type JsonObject } from "../src/transcript.ts";

test("known tools map to native tool parts, everything else stays visible as plaintext", () => {
  const t = new Transcript("ses_x");
  t.addUser("msg_factory_1", "Bitte prüfen", 1);
  t.assistant("api_1", "claude-test", "factory-anthropic", [
    { type: "thinking", thinking: "überlege" },
    { type: "tool_use", id: "toolu_1", name: "Read", input: { file_path: "src/a.rs", offset: 1 } },
    { type: "tool_use", id: "toolu_2", name: "mcp__github__get_issue", input: { number: 7 } },
    { type: "tool_use", id: "toolu_3", name: "Grep", input: { pattern: "x", "-i": true } },
  ], { input_tokens: 10, output_tokens: 5 }, null, 2);
  t.toolResult("toolu_1", [{ type: "text", text: "fn main() {}" }], false, 3);
  t.toolResult("toolu_2", "issue body", false, 3);
  t.assistant("api_2", "claude-test", "factory-anthropic", [{ type: "text", text: "Fertig." }], null, null, 4);
  t.finish(true, 5, 0.01, null);

  const [user, first, last] = t.messages as JsonObject[];
  assert.deepEqual(user, { id: "msg_factory_1", sessionID: "ses_x", type: "user", text: "Bitte prüfen", time: { created: 1 } });
  const parts = first.content as JsonObject[];
  assert.equal(parts[0].type, "reasoning");
  assert.deepEqual(parts[1].state, { status: "completed", input: { filePath: "src/a.rs", offset: 1 }, metadata: {},
    content: [{ type: "text", text: "fn main() {}" }] });
  assert.match(String(parts[2].text), /^\[claude-code:tool mcp__github__get_issue completed\][\s\S]*issue body/);
  assert.match(String(parts[3].text), /\[claude-code:tool Grep running\][\s\S]*"-i": true/);
  assert.equal(first.finish, "tool-calls");
  assert.equal(last.finish, "stop");
  assert.deepEqual(last.time, { created: 4, completed: 5 });
  assert.equal(last.cost, 0.01);
});

test("handoff tool keeps its native name with an empty input object", () => {
  const t = new Transcript("ses_x");
  t.assistant("api", "m", "p", [{ type: "tool_use", id: "toolu_h", name: "mcp__factory__factory_handoff", input: {} }], null, null, 1);
  const part = (t.messages[0].content as JsonObject[])[0];
  assert.equal(part.name, "factory_handoff");
  assert.deepEqual((part.state as JsonObject).input, {});
});
