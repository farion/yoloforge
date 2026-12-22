// Location-scoped control-plane tools. No project, shell, Git, subagents or MCPs.
export async function registerOrchestratorTools(ctx, registerFactoryValues) {
  await registerFactoryValues(ctx)
  const allowed = new Set(["factory_list_runners"])
  await ctx.tool.transform(editor => {
    for (const tool of editor.list()) {
      if (!allowed.has(tool.id)) editor.remove(tool.id)
    }
  })
  await ctx.mcp.transform(editor => {
    for (const [id] of editor.list()) editor.remove(id)
  })
  await ctx.session.hook("context", event => {
    for (const name of Object.keys(event.tools)) {
      if (!allowed.has(name)) delete event.tools[name]
    }
  })
}
