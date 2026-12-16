import { Plugin } from "@opencode/plugin"
import { registerProjectKnowledge, registerFactoryValues } from "./project-knowledge.js"

const toolName = "factory_propose_follow_up_intent"
const createToolName = "factory_create_intent"
const approval = "factory_direct_propose_finish"

export default Plugin.define({
  id: "yoloforge.direct-intents",
  async setup(ctx) {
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
      for (const create of [false, true]) editor.add({
        name: create ? createToolName : toolName,
        description: create
          ? "Create and enqueue an Intent after user confirmation. For an Intent draft, set enqueue=false to save without enqueueing. Use for explicit requests to create an Intent or Intent draft; never merely describe a brief instead."
          : "Prepare an editable follow-up brief only for the explicit Factory follow-up drafting request.",
        options: { codemode: false },
        input: {
          type: "object",
          properties: {
            title: { type: "string", minLength: 1, maxLength: 80 },
            prompt: { type: "string", minLength: 1, maxLength: 12000, description: FACTORY_INTENT_BRIEF_DESCRIPTION },
            ...(create ? { enqueue: { type: "boolean", description: "true: create and enqueue Intent; false: save Intent draft without enqueueing" } } : {}),
          },
          required: create ? ["title", "prompt", "enqueue"] : ["title", "prompt"],
          additionalProperties: false,
        },
        execute: async (input, context) => {
          if (!await isDirect(context.sessionID)) throw new Error("Intent creation is only available in a Direct")
          const title = input.title.trim()
          const prompt = input.prompt.trim()
          if (create && typeof input.enqueue !== "boolean") throw new Error("Specify whether to enqueue or save a draft")
          if (!title || /[\u0000-\u001f\u007f]/u.test(title) || !prompt ||
            /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]/u.test(prompt) ||
            new TextEncoder().encode(prompt).length > 24 * 1024) throw new Error("Invalid Intent title or brief")
          await ctx.permission.assert({
            sessionID: context.sessionID,
            agent: context.agent,
            source: { type: "tool", messageID: context.messageID, id: context.id },
            action: create ? "factory_direct_intent" : approval,
            resources: ["intent_without_changes"],
            save: [],
            metadata: { direct_intent: { title, prompt, enqueue: create ? input.enqueue : false } },
          })
          return { content: create
            ? input.enqueue
              ? "The Factory saved and enqueued the Intent after confirmation. The saved Intent is linked in the chat. The Direct stays open."
              : "The Factory saved the Intent draft after confirmation without enqueueing it. The saved draft is linked in the chat. The Direct stays open."
            : "The proposal was recorded for user review. No Intent has been created yet. The Direct stays open and can receive more prompts." }
        },
      })
    })
    await ctx.session.hook("context", async (event) => {
      if (!event.sessionID || !await canHandoff(event.sessionID)) delete event.tools[FACTORY_HANDOFF_ACTION]
      if (!event.sessionID || !await isDirect(event.sessionID)) delete event.tools[toolName]
      if (!event.sessionID || !await isDirect(event.sessionID)) delete event.tools[createToolName]
      else {
        event.system.push({ type: "text", text: FACTORY_DIRECT_SYSTEM })
        delete event.tools.question
      }
    })
  },
})
