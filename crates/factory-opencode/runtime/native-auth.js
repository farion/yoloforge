// Only the private central OpenCode host exposes this RPC. Factory authorizes the
// access binding before calling it; runners cannot choose arbitrary credentials.
export async function registerNativeAuth(ctx, Rpc, {
  nativeDefinition, authorizeNativeRequest, catalog, observeCatalog, activateNative = async () => {},
}) {
  const bindings = new Map()
  const connectionSchema = { type: "object", properties: {
    type: { const: "credential" }, id: { type: "string" },
    label: { type: "string" }, method: { enum: ["oauth","key"] },
  }, required: ["type", "id", "label", "method"], additionalProperties: false }
  const definition = Rpc.define({
    id: "yoloforge.native-auth",
    methods: { ready: {
      input: {type:"object",additionalProperties:false},
      output: {type:"object",properties:{ready:{const:true}},required:["ready"],additionalProperties:false},
    }, resolve: {
      input: { type: "object", properties: {
        connection: connectionSchema,
        providerID: {type:"string"},
        endpoint: {type:"string"},
         models: {type:"array",items:{type:"string"}},
        authorizationOnly: {type:"boolean"},
      }, required: ["connection"], additionalProperties: false },
      output: { type: "object" },
    }, bind: {
      input: { type: "object", properties: {
        access: { type: "object", properties: { id: { type: "string" }, name: { type: "string" },
          models: { type: "array", items: { type: "string" } } }, required: ["id","name","models"], additionalProperties: false },
        connection: connectionSchema,
        providerID: {type:"string"},
        endpoint: {type:"string"},
      }, required: ["access","connection"], additionalProperties: false },
      output: { type: "object" },
    } },
    events: {},
  })
  async function resolve({ connection, providerID = "openai", endpoint, models: ids }, authorizationOnly = false) {
    // Native OpenCode owns refresh, locking, persistence and token rotation.
    const credential = await ctx.integration.connection.resolve(connection)
    const copilot = providerID === "github-copilot"
    if (providerID === "openai") {
      if (credential?.type !== "oauth" || !credential.access ||
          credential.expires <= Date.now() || !credential.metadata?.accountID) {
        throw new Error("ChatGPT sign-in needs authentication")
      }
    } else if (copilot ? credential?.type !== "oauth" || !credential.refresh :
      credential?.type !== "key" || typeof credential.key !== "string") {
      throw new Error("Native provider needs authentication")
    }
    // Copilot uses the GitHub device token itself as a bearer token. It is not
    // a rotating refresh token. Delegate in memory, never as a persisted login.
    const grant = providerID === "openai"
      ? {access:credential.access,expires:credential.expires,accountID:credential.metadata.accountID}
      : copilot ? {access:credential.refresh,expires:Date.now()+300_000,
        metadata:Object.fromEntries(["enterpriseUrl","apiEndpoint"].flatMap(key =>
          typeof credential.metadata?.[key] === "string" ? [[key,credential.metadata[key]]] : []))}
        : {key:credential.key,expires:Date.now()+300_000}
    if (authorizationOnly) return {credential:grant}
    const inventory = catalog && ids
      ? await catalog(providerID,ids,endpoint,credential)
      : {models:(await ctx.model.list()).filter(model => model.providerID === providerID)}
    const clean = item => {
      const copy = structuredClone(item)
      for (const key of ["apiKey","accessToken","authToken","auth"]) delete copy.settings?.[key]
      for (const key of Object.keys(copy.headers ?? {})) {
        if (/authorization|api[-_]?key|cookie/iu.test(key)) delete copy.headers[key]
      }
      // Native model objects contain optional fields set to undefined.
      // RPC validates JSON before transport serialization, so omit those
      // fields here rather than letting a valid login fail output validation.
      return JSON.parse(JSON.stringify(copy))
    }
    return {credential:grant,models:inventory.models.map(clean),
      ...inventory.provider ? {provider:clean(inventory.provider)} : {}}
  }
  await ctx.provider.transform(editor => {
    observeCatalog?.(editor)
    for (const binding of bindings.values()) editor.add(binding.definition)
  })
  await ctx.rpc.register(definition, {
    ready:() => ({ready:true}),
    resolve:({authorizationOnly = false,...input}) => resolve(input,authorizationOnly),
    bind: async ({ access, connection, providerID = "openai", endpoint }) => {
      const signature = JSON.stringify({access,connection,providerID,endpoint})
      if (bindings.get(access.id)?.signature === signature && bindings.get(access.id)?.ready) return {}
      const input = {connection,providerID,endpoint,models:access.models}
      const value = await resolve(input)
      bindings.set(access.id,{signature,input,value,definition:nativeDefinition(access,value)})
      await ctx.provider.reload()
      await activateNative(access,value,() => resolve(input))
      bindings.get(access.id).ready = true
      return {}
    },
  })
  await ctx.session.hook("model.request", async event => {
    const binding = bindings.get(event.model.providerID)
    if (!binding) return
    // Resolve only authorization on each dispatch; do not rebuild the model
    // catalog or make discovery requests for each inference call.
    const current = await resolve(binding.input,true)
    authorizeNativeRequest(event,current.credential,binding.value)
  })
  for (const kind of ["context","compaction"]) {
    await ctx.session.hook(kind,event => {
      if (bindings.get(event.model.providerID)?.input.providerID === "openai") delete event.options.maxTokens
    })
  }
}
