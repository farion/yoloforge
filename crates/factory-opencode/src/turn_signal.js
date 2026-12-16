// A model-authored signal, never inferred from the answer's wording.
export const turnSignalGuidance = `Before finishing each turn, call factory_turn_signal with idle or needs_input and a short reason. Use needs_input whenever the user must answer, decide, approve, or accept an offered action (including creating an Intent or Release), even without a question tool. Use idle only if no user action is pending. Call it after your work and before your final answer; never append metadata to the answer. Preserve the complete original answer.`

export function validTurnSignal(input) {
  return input && !Array.isArray(input) &&
    Object.keys(input).every(key => ["status", "reason"].includes(key)) &&
    ["idle", "needs_input"].includes(input.status) &&
    typeof input.reason === "string" && input.reason.trim().length > 0 &&
    Array.from(input.reason).length <= 240
}

export async function registerTurnSignal(ctx) {
  await ctx.tool.transform(editor => editor.add({
    name: "factory_turn_signal",
    description: "Supply the current turn's structured attention metadata before the final answer. needs_input includes answers, decisions, approvals and offered actions; idle means no user action is pending.",
    options: { codemode: false },
    input: {
      type: "object",
      properties: {
        status: { type: "string", enum: ["idle", "needs_input"] },
        reason: { type: "string", minLength: 1, maxLength: 240 },
      },
      required: ["status", "reason"], additionalProperties: false,
    },
    execute: async (input, context) => {
      if (!validTurnSignal(input)) throw new Error("Supply idle or needs_input and a non-empty reason (at most 240 characters).")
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
