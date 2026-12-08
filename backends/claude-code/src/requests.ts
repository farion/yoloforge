// Pending permissions and agent questions in the Factory's NativeQuestionPayload
// shape. Every decision comes from the Runner; nothing is answered locally.
import { randomBytes } from "node:crypto";
import { HANDOFF_ACTION } from "./policy.ts";
import type { Json, JsonObject } from "./transcript.ts";

export type Kind = "permission" | "form";
export type Outcome =
  | { behavior: "allow"; answers?: Record<string, string> }
  | { behavior: "deny"; message: string };

type Pending = { session: string; kind: Kind; payload: JsonObject; settle: (outcome: Outcome) => void };

export class ReplyError extends Error {}

type Question = { question?: unknown; header?: unknown; multiSelect?: unknown; options?: unknown };

function formFields(questions: Question[]): JsonObject[] {
  return questions.map((q, index) => {
    const options = Array.isArray(q.options) ? q.options as { label?: unknown; description?: unknown }[] : [];
    return {
      key: `q${index}`,
      type: q.multiSelect === true ? "multiselect" : "string",
      title: typeof q.header === "string" ? q.header : `Frage ${index + 1}`,
      description: typeof q.question === "string" ? q.question : JSON.stringify(q),
      required: true,
      custom: true,
      options: options.map((o) => ({ value: String(o.label), label: String(o.label),
        ...(typeof o.description === "string" ? { description: o.description } : {}) })),
    };
  });
}

export class Requests {
  private pending = new Map<string, Pending>();
  private answeredForms = new Map<string, JsonObject>();

  list(session: string, kind: Kind): JsonObject[] {
    return [...this.pending.values()].filter((p) => p.session === session && p.kind === kind).map((p) => p.payload);
  }

  detail(session: string, id: string): JsonObject | null {
    const pending = this.pending.get(id);
    // The Runner compares a detail without `state` against the listed payload.
    if (pending?.session === session) return pending.kind === "form" ? { ...pending.payload, state: { status: "pending" } } : pending.payload;
    const answered = this.answeredForms.get(id);
    return answered && answered.sessionID === session ? answered : null;
  }

  hasPending(session: string): boolean {
    return [...this.pending.values()].some((p) => p.session === session);
  }

  permission(session: string, action: string, resource: string, toolUseId: string, messageId: string, summary: string): Promise<Outcome> {
    const id = `per_cc_${randomBytes(12).toString("hex")}`;
    const payload: JsonObject = {
      id, sessionID: session, action, resources: [action === HANDOFF_ACTION ? toolUseId : resource], save: [],
      source: { type: "tool", id: toolUseId, messageID: messageId },
      metadata: action === HANDOFF_ACTION ? { factory_handoff: {} } : { tool: { id: toolUseId, messageID: messageId } },
      description: summary,
    };
    return this.wait(id, session, "permission", payload);
  }

  form(session: string, input: Record<string, unknown>, toolUseId: string, messageId: string): Promise<Outcome> {
    const id = `frm_cc_${randomBytes(12).toString("hex")}`;
    const questions = Array.isArray(input.questions) ? input.questions as Question[] : [];
    const payload: JsonObject = {
      id, sessionID: session, title: "Frage von Claude Code", fields: formFields(questions),
      metadata: { tool: { id: toolUseId, messageID: messageId } },
    };
    return this.wait(id, session, "form", payload).then((outcome) => {
      if (outcome.behavior !== "allow" || !outcome.answers) return outcome;
      const answers: Record<string, string> = {};
      questions.forEach((q, i) => { answers[String(q.question)] = (outcome.answers as Record<string, string>)[`q${i}`] ?? ""; });
      return { behavior: "allow", answers };
    });
  }

  /** Throws ReplyError (HTTP 400) for an invalid answer, returns false for an unknown request. */
  reply(session: string, id: string, body: unknown): boolean {
    const pending = this.pending.get(id);
    if (!pending || pending.session !== session) return false;
    const outcome = pending.kind === "permission" ? permissionOutcome(body) : formOutcome(pending.payload, body);
    this.pending.delete(id);
    if (pending.kind === "form" && outcome.behavior === "allow") {
      this.answeredForms.set(id, { ...pending.payload, state: { status: "answered", answer: (body as { answer: Json }).answer } });
    }
    pending.settle(outcome);
    return true;
  }

  /** Interrupt or shutdown: open requests end without a grant. */
  cancel(session: string, message: string): void {
    for (const [id, p] of this.pending) {
      if (p.session !== session) continue;
      this.pending.delete(id);
      p.settle({ behavior: "deny", message });
    }
  }

  private wait(id: string, session: string, kind: Kind, payload: JsonObject): Promise<Outcome> {
    return new Promise((settle) => this.pending.set(id, { session, kind, payload, settle }));
  }
}

function permissionOutcome(body: unknown): Outcome {
  const decision = typeof body === "object" && body !== null ? (body as { decision?: unknown }).decision : undefined;
  // "always" is honoured once: the sidecar keeps no standing grants of its own.
  if (decision === "once" || decision === "always") return { behavior: "allow" };
  if (decision === "reject") return { behavior: "deny", message: "Die Factory hat diese Aktion abgelehnt." };
  throw new ReplyError("decision muss once, always oder reject sein");
}

function formOutcome(payload: JsonObject, body: unknown): Outcome {
  const answer = typeof body === "object" && body !== null ? (body as { answer?: unknown }).answer : undefined;
  if (typeof answer !== "object" || answer === null || Array.isArray(answer)) throw new ReplyError("answer muss ein Objekt sein");
  const answers: Record<string, string> = {};
  for (const field of payload.fields as JsonObject[]) {
    const key = String(field.key);
    const value = (answer as Record<string, unknown>)[key];
    // shortcut: multi-select answers are joined with ", " for AskUserQuestion; verify against a real CLI run.
    if (Array.isArray(value) && value.every((v) => typeof v === "string")) answers[key] = value.join(", ");
    else if (typeof value === "string" && value.trim() !== "") answers[key] = value;
    else throw new ReplyError(`Antwort für ${key} fehlt`);
  }
  return { behavior: "allow", answers };
}
