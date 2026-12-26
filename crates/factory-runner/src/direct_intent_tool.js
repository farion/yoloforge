import { Plugin } from "@opencode/plugin"
import { registerFactoryContext, registerProjectKnowledge, registerFactoryValues } from "./project-knowledge.js"

export default Plugin.define({
  id: "yoloforge.direct-intents",
  async setup(ctx) {
    await registerFactoryContext(ctx, FACTORY_CONTEXT_SYSTEM)
    await registerProjectKnowledge(ctx)
    await registerFactoryValues(ctx)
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
    })
    await ctx.session.hook("context", async (event) => {
      if (!event.sessionID || !await canHandoff(event.sessionID)) delete event.tools[FACTORY_HANDOFF_ACTION]
      if (event.sessionID && await isDirect(event.sessionID)) {
        event.system.push({ type: "text", text: FACTORY_DIRECT_SYSTEM })
        if (FACTORY_CHAT_BUILD_GUIDANCE) {
          event.system.push({ type: "text", text: FACTORY_CHAT_BUILD_GUIDANCE })
        }
        delete event.tools.question
      }
    })
  },
})
