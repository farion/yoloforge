import { Plugin } from "@opencode/plugin"

const toolName = "factory_propose_direct_completion"
const approval = "factory_direct_propose_finish"

export default Plugin.define({
  id: "yoloforge.direct-intents",
  async setup(ctx) {
    const isDirect = async (sessionID) => {
      const session = await ctx.session.get({ sessionID })
      return session.metadata?.factory_direct === true && !session.parentID
    }
    const canHandoff = async (sessionID) => {
      const session = await ctx.session.get({ sessionID })
      const command = session.metadata?.factory_command
      return typeof command === "string" && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/u.test(command) &&
        sessionID === `ses_factory_${command.replaceAll("-", "")}` && session.id === sessionID &&
        !session.parentID &&
        session.metadata?.factory_direct !== true &&
        Array.isArray(session.permissions) &&
        session.permissions.some(rule => rule.action === FACTORY_HANDOFF_ACTION &&
          rule.resource === "*" && rule.effect === "ask")
    }
    await ctx.tool.transform((editor) => {
      editor.add({
        name: FACTORY_HANDOFF_ACTION,
        description: FACTORY_HANDOFF_DESCRIPTION,
        options: { codemode: false },
        input: { type: "object", properties: {}, additionalProperties: false },
        execute: async (_input, context) => {
          if (!await canHandoff(context.sessionID)) throw new Error("Handoff is only available in the current Factory implementation session")
          await ctx.permission.assert({
            sessionID: context.sessionID,
            agent: context.agent,
            source: { type: "tool", messageID: context.messageID, id: context.id },
            action: FACTORY_HANDOFF_ACTION,
            resources: [context.id],
            save: [],
            metadata: { factory_handoff: {} },
          })
          return { content: "The Factory saved the handoff request for this Intent. Report actual changes and tests and end the turn. Review starts only after the Runner confirms the completed review snapshot. Nothing has been merged, released or deployed by this tool." }
        },
      })
      editor.add({
        name: toolName,
        description: "Propose how to finish this Direct without closing it. The user can keep chatting or choose ‘Direct abschließen …’ in the session menu to review the proposal.",
        options: { codemode: false },
        input: {
          type: "object",
          properties: {
            title: { type: "string", minLength: 1, maxLength: 80 },
            prompt: { type: "string", minLength: 1, maxLength: 12000, description: FACTORY_INTENT_BRIEF_DESCRIPTION },
            action: { type: "string", enum: ["intent_with_changes", "intent_without_changes", "adopt", "discard"] },
          },
          required: ["title", "prompt", "action"],
          additionalProperties: false,
        },
        execute: async (input, context) => {
          if (!await isDirect(context.sessionID)) throw new Error("Intent creation is only available in a Direct")
          const title = input.title.trim()
          const prompt = input.prompt.trim()
          if (!title || /[\u0000-\u001f\u007f]/u.test(title) || !prompt ||
            /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/u.test(prompt) ||
            new TextEncoder().encode(prompt).length > 24 * 1024) throw new Error("Invalid Intent title or brief")
          await ctx.permission.assert({
            sessionID: context.sessionID,
            agent: context.agent,
            source: { type: "tool", messageID: context.messageID, id: context.id },
            action: approval,
            resources: [input.action],
            save: [],
            metadata: { direct_intent: { title, prompt, enqueue: false } },
          })
          return { content: "The proposal was recorded. The Direct stays open unless the user has already started closing it. No changes were adopted or discarded and no Intent was created. Tell the user they can keep chatting or open ‘Direct abschließen …’ in the session menu to review and confirm the proposal." }
        },
      })
    })
    await ctx.session.hook("context", async (event) => {
      if (!event.sessionID || !await canHandoff(event.sessionID)) delete event.tools[FACTORY_HANDOFF_ACTION]
      if (!event.sessionID || !await isDirect(event.sessionID)) delete event.tools[toolName]
      else delete event.tools.question
    })
  },
})
