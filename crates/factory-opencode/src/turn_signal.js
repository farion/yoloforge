// A model-authored signal, never inferred from the answer's wording.
export const turnSignalGuidance = `Before finishing each turn, call factory_turn_signal with completed or needs_input and a short reason. Use needs_input by default: the chat is back with the user for continuation, review, acceptance, a next-step or archive decision, answers, approvals, or an offered action (including creating an Intent or Release), even without a question tool. Use completed only when the user's entire request is genuinely finished and no continuation, acceptance, decision or other user action remains. Finishing an answer, stopping execution or saying "done" is not chat completion. Merely being able to send another prompt does not invalidate a genuinely completed request. idle is a legacy non-completion signal; do not use it for new turns. Call it after your work and before your final answer; never append metadata to the answer. Preserve the complete original answer.`

export function validTurnSignal(input) {
  return input && !Array.isArray(input) &&
    Object.keys(input).every(key => ["status", "reason"].includes(key)) &&
    ["idle", "needs_input", "completed"].includes(input.status) &&
    typeof input.reason === "string" && input.reason.trim().length > 0 &&
    Array.from(input.reason).length <= 240
}

export async function registerTurnSignal(ctx) {
  await ctx.tool.transform(editor => editor.add({
    name: "factory_turn_signal",
    description: "Classify the chat before the final answer. needs_input (default): back with the user for continuation, acceptance, a next-step/archive decision or offered action. completed: the entire request is finished with nothing pending. idle is legacy and does not complete a chat.",
    options: { codemode: false },
    input: {
      type: "object",
      properties: {
        status: { type: "string", enum: ["completed", "needs_input", "idle"] },
        reason: { type: "string", minLength: 1, maxLength: 240 },
      },
      required: ["status", "reason"], additionalProperties: false,
    },
    execute: async (input, context) => {
      if (!validTurnSignal(input)) throw new Error("Supply completed or needs_input and a non-empty reason (at most 240 characters); idle is legacy.")
      const session = await ctx.session.get({ sessionID: context.sessionID })
      await ctx.session.update({
        sessionID: context.sessionID,
        metadata: { ...session.metadata, factory_turn_signal: {
          ...input, message_id: context.messageID,
        } },
      })
      return { content: "Turn metadata saved." }
    },
  }))
  await ctx.session.hook("context", event => {
    event.system.push({ type: "text", text: turnSignalGuidance })
  })
}
