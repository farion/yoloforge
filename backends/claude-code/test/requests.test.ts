import test from "node:test";
import assert from "node:assert/strict";
import { Requests, ReplyError } from "../src/requests.ts";
import type { JsonObject } from "../src/transcript.ts";

test("AskUserQuestion becomes a native form and the answer flows back keyed by question text", async () => {
  const requests = new Requests();
  const input = { questions: [
    { question: "Welche Datenbank?", header: "DB", multiSelect: false, options: [{ label: "Postgres", description: "relational" }, { label: "SQLite", description: "lokal" }] },
    { question: "Welche Ziele?", header: "Ziele", multiSelect: true, options: [{ label: "Linux", description: "" }, { label: "macOS", description: "" }] },
  ] };
  const outcome = requests.form("ses_a", input, "toolu_q", "msg_cc_1");
  const [form] = requests.list("ses_a", "form");
  assert.equal(form.state, undefined);
  assert.equal((requests.detail("ses_a", String(form.id))?.state as JsonObject).status, "pending");
  const fields = form.fields as JsonObject[];
  assert.deepEqual(fields.map((f) => [f.key, f.type]), [["q0", "string"], ["q1", "multiselect"]]);
  assert.deepEqual((fields[0].options as JsonObject[])[0], { value: "Postgres", label: "Postgres", description: "relational" });
  assert.throws(() => requests.reply("ses_a", String(form.id), { answer: { q0: "Postgres" } }), ReplyError);
  assert.equal(requests.reply("ses_b", String(form.id), { answer: {} }), false);
  assert.ok(requests.reply("ses_a", String(form.id), { answer: { q0: "Postgres", q1: ["Linux", "macOS"] } }));
  assert.deepEqual(await outcome, { behavior: "allow", answers: { "Welche Datenbank?": "Postgres", "Welche Ziele?": "Linux, macOS" } });
  assert.equal((requests.detail("ses_a", String(form.id))?.state as JsonObject).status, "answered");
});

test("cancel denies open requests instead of granting them", async () => {
  const requests = new Requests();
  const pending = requests.permission("ses_a", "bash", "ls", "toolu_1", "", "Bash: ls");
  requests.cancel("ses_a", "unterbrochen");
  assert.deepEqual(await pending, { behavior: "deny", message: "unterbrochen" });
  assert.equal(requests.hasPending("ses_a"), false);
});
