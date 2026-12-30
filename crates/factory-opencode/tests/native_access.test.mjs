import assert from "node:assert/strict"
import { readFile, mkdtemp, writeFile, symlink, rm } from "node:fs/promises"
import os from "node:os"
import { pathToFileURL } from "node:url"
import path from "node:path"
import test from "node:test"

async function load(file) {
  const source = await readFile(new URL(`../runtime/${file}`, import.meta.url), "utf8")
  return import(`data:text/javascript;base64,${Buffer.from(source).toString("base64")}`)
}
const { registerNativeAuth } = await load("native-auth.js")
const { registerNativeModels, nativeDefinition, authorizeNativeRequest } = await load("native-models.js")
const { scopedProviderEditor, scopedModelEditor } = await load("native-scope.js")
const { liteLlmModels } = await load("native-catalog.js")

const accessA = "factory-openai-00000000-0000-4000-8000-000000000001"
const accessB = "factory-openai-00000000-0000-4000-8000-000000000002"
const nativeModel = {
  id: "gpt-6.2-sol", modelID: "gpt-6.2-sol", providerID: "openai", type: "chat", enabled: true,
  package: "@opencode/ai/providers/openai/responses",
  settings: { baseURL: "https://chatgpt.com/backend-api/codex", transport: "websocket", encoding: "zstd" },
  limit: { input: 500000, context: 628000, output: 128000 },
  capabilities: { tools: true, freeform: ["text", "lark", "regex"], input: ["text", "image", "pdf"] },
  variants: [{ id: "high", settings: { reasoningEffort: "high" } }], cost: [],
}
const value = (account, expires = 200000) => ({
  credential: { access: `access-${account}`, accountID: account, expires }, models: [nativeModel],
})

test("native aliases satisfy the installed pinned OpenCode schemas without services or a database", {
  skip: !process.env.FACTORY_TEST_OPENCODE_MODULES,
}, async () => {
  const root = process.env.FACTORY_TEST_OPENCODE_MODULES
  const module = file => import(pathToFileURL(path.join(root,file)).href)
  const { Schema, Effect, Layer, Context } = await module("effect/dist/index.js")
  const { AISDKNative } = await module("@opencode/core/dist/aisdk-native.js")
  const { ModelResolver } = await module("@opencode/core/dist/model-resolver.js")
  const { Provider: Providers } = await module("@opencode/core/dist/provider.js")
  const { Model: Models } = await module("@opencode/core/dist/model.js")
  const { Integration } = await module("@opencode/core/dist/integration.js")
  const { AISDK } = await module("@opencode/core/dist/aisdk.js")
  const { Npm } = await module("@opencode/util/dist/npm.js")
  const { Info: Provider } = await module("@opencode/schema/dist/provider.js")
  const { Info: Model } = await module("@opencode/schema/dist/model.js")
  const native = { ...Model.default("openai","gpt-6.2-sol"), ...nativeModel,
    capabilities: { ...Model.default("openai","x").capabilities, ...nativeModel.capabilities } }
  const definition = nativeDefinition({id:accessA,name:"A",models:[native.id]},{models:[native]})
  Schema.decodeUnknownSync(Provider)(definition.info)
  Schema.decodeUnknownSync(Model)(definition.models[0])
  // Config loading and editor.update both run this compatibility rewrite.
  // Merely decoding Provider.Info misses boolean apiKey becoming undefined.
  const builtins = new Set([native.package])
  const rewrite = target => AISDKNative.rewrite(target,{
    builtins,specifier:target.package,providerID:accessA,canonical:"openai",
  })
  const broken = {...definition.info,settings:{apiKey:false}}
  rewrite(broken)
  assert.throws(() => AISDKNative.mergeOverlay(broken.settings,{}),/Expected JSON value/u)
  const bootstrap = {...definition.info,settings:{apiKey:""}}
  rewrite(bootstrap)
  const settings = AISDKNative.mergeOverlay(bootstrap.settings,{})
  assert.equal(settings.apiKey,"")
  assert.equal(definition.info.settings.apiKey,false)
  assert.equal(definition.models[0].settings.apiKey,false)
  // Run the real resolver, not module.model(...,{apiKey:false}), which
  // bypasses the broken compatibility path. Keyless dispatch must preserve
  // our hook's bearer token even when no native credential is selected.
  await Effect.runPromise(Effect.gen(function* () {
    const context = yield* Layer.build(ModelResolver.layer.pipe(Layer.provide(Layer.mergeAll(
      Layer.succeed(Providers.Service,{get:() => Effect.succeed(definition.info)}),
      Layer.succeed(Models.Service,{}),
      Layer.succeed(Integration.Service,{connection:{active:() => Effect.succeed(undefined)}}),
      Layer.succeed(AISDK.Service,{}),
      Layer.succeed(Npm.Service,{}),
    ))))
    const resolver = Context.get(context,ModelResolver.Service)
    const resolved = yield* resolver.resolveModel(definition.models[0])
    const headers = {authorization:"Bearer bound-account"}
    assert.deepEqual(yield* resolved.model.route.auth.apply({headers}),headers)
  }).pipe(Effect.scoped))
  const directory = await mkdtemp(path.join(os.tmpdir(),"factory-native-modules-"))
  try {
    await writeFile(path.join(directory,"package.json"),'{"type":"module"}')
    await symlink(root,path.join(directory,"node_modules"))
    for (const file of ["native-runtime.js","native-scope.js","native-catalog.js","native-models.js","native-auth.js"]) {
      await writeFile(path.join(directory,file),await readFile(new URL(`../runtime/${file}`,import.meta.url)))
    }
    const {nativePlugin} = await import(pathToFileURL(path.join(directory,"native-runtime.js")).href)
    assert.equal(nativePlugin("client").id,"yoloforge.native-models")
    const registration = Effect.succeed({dispose:Effect.void})
    await Effect.runPromise(nativePlugin("client").effect({
      options:{factory:"https://factory.example",accesses:[]},
      provider:{transform:() => registration,reload:() => Effect.void},
      session:{hook:() => registration},
    }).pipe(Effect.scoped))
    // The real external host supplies Scope, not private Core services.
    // Exercise the broker RPC as well as client startup in that context.
    let handlers
    const brokerHooks=new Map()
    await Effect.runPromise(Effect.gen(function* () {
      yield* nativePlugin("broker").effect({
        provider:{transform:() => registration,reload:() => Effect.void},
        model:{list:() => Effect.succeed({data:[native]})},
        integration:{connection:{resolve:() => Effect.succeed({
          type:"oauth",access:"native-access",refresh:"private-refresh",
          expires:Date.now()+60_000,metadata:{accountID:"account"},
        })}},
        rpc:{register:(_definition,value) => {
          handlers=value
          return registration
        }},
        session:{hook:(name,callback) => {
          brokerHooks.set(name,callback)
          return registration
        }},
      })
      assert.deepEqual(yield* handlers.ready({}),{ready:true})
      for (const kind of ["context","compaction"]) {
        yield* brokerHooks.get(kind)({model:{providerID:"unrelated"},options:{maxTokens:123}})
      }
      const resolved=yield* handlers.resolve({
        connection:{type:"credential",id:"credential",label:"OpenAI",method:"oauth"},
      })
      assert.equal(resolved.credential.access,"native-access")
      assert.equal(resolved.credential.accountID,"account")
      assert.equal("refresh" in resolved.credential,false)
      assert.equal(resolved.models[0].id,native.id)
      assert.deepEqual(resolved,JSON.parse(JSON.stringify(resolved)))
    }).pipe(Effect.scoped))
  } finally { await rm(directory,{recursive:true,force:true}) }
})

async function fixture({ available = true, valueFor, activateNative, shared, scope, start=100000 } = {}) {
  let time = start, tick, reloads = 0, calls = 0, transform
  const hooks = new Map(), definitions = new Map()
  let enabled = available
  const ctx = {
    options: { factory: "https://factory.example", key: "control-key", accesses: [
      { id: accessA, name: "A", models: ["gpt-6.2-sol"] },
      { id: accessB, name: "B", models: ["gpt-6.2-sol"] },
    ] },
    provider: {
      transform: callback => { transform = callback },
      reload: async () => { reloads++ },
    },
    session: { hook: (name, callback) => hooks.set(name, callback) },
  }
  const request = async (url, options) => {
    calls++
    assert.match(url, /^https:\/\/factory\.example\/v1\/model-access\/factory-openai-[\da-f-]+\/native$/u)
    assert.equal(options.headers.authorization, "Bearer control-key")
    assert.equal(options.redirect, "error")
    return enabled ? Response.json(valueFor
      ? valueFor(url.includes(accessA) ? "A" : "B",time + 100000)
      : value(url.includes(accessA) ? "A" : "B", time + 100000)) :
      new Response("", { status: 503 })
  }
  const cleanup = await registerNativeModels(ctx, { request, now: () => time,definitions:shared,scope,
    every: callback => { tick = callback; return 1 }, cancel: () => {}, activateNative })
  const materialize = () => transform({
    add: definition => definitions.set(definition.info.id, definition),
    remove: id => definitions.delete(id),
  })
  return { hooks, definitions, materialize, cleanup, tick: () => tick(),
    calls: () => calls, reloads: () => reloads,
    advance: ms => { time += ms }, enable: () => { enabled = true },
  }
}

for (const [canonical, runtime, header, endpoint] of [
  ["google","google","x-goog-api-key","https://generativelanguage.googleapis.com/v1beta"],
  ["anthropic","anthropic","x-api-key","https://api.anthropic.com/v1"],
  ["openrouter","openrouter","authorization","https://openrouter.ai/api/v1"],
  ["litellm","openai-compatible","authorization","https://models.example/proxy/v1"],
  ["ollama","openai-compatible",undefined,"http://127.0.0.1:11434/v1"],
  ["github-copilot","openai/responses","authorization","https://api.githubcopilot.com"],
]) test(`${canonical}: native metadata and direct account-isolated authorization for Runner`, async () => {
  const activated = []
  const model = {...nativeModel,package:`@opencode/ai/providers/${runtime}`,
    settings:{baseURL:endpoint}}
  const f = await fixture({
    valueFor:(account,expires) => ({
      provider:{id:canonical,package:model.package,settings:{baseURL:endpoint}},
      credential:canonical === "github-copilot" ? {access:`copilot-${account}`,expires}
        : {key:canonical === "ollama" ? "" : `key-${account}`,expires},
      models:[model],
    }),
    activateNative:async access => { activated.push(access.id) },
  })
  f.materialize()
  assert.equal(activated.length,2)
  for (const [id,account] of [[accessA,"A"],[accessB,"B"]]) {
    const definition = f.definitions.get(id)
    assert.equal(definition.info.canonical,canonical)
    assert.equal(definition.models[0].package,model.package)
    assert.deepEqual(definition.models[0].limit,model.limit)
    assert.deepEqual(definition.models[0].variants,model.variants)
    assert.equal(definition.info.integrationID,id)
    const event = {model:{providerID:id,id:model.id},
      baseURL:canonical === "github-copilot" ? `${endpoint}/v1` : "https://project.invalid",
      headers:{},sessionID:"preserved"}
    await f.hooks.get("model.request")(event)
    assert.equal(event.baseURL,canonical === "github-copilot" ? `${endpoint}/v1` : endpoint)
    if (header) assert.equal(event.headers[header],
      canonical === "github-copilot" ? `Bearer copilot-${account}` :
        `${header === "authorization" ? "Bearer " : ""}key-${account}`)
    else assert.deepEqual(event.headers,{})
    const compaction = {model:event.model,options:{maxTokens:1234}}
    f.hooks.get("compaction")(compaction)
    assert.equal(compaction.options.maxTokens,1234,"Only ChatGPT removes generation limits")
    assert.ok(!JSON.stringify(definition).includes("key-A"))
    assert.ok(!JSON.stringify(definition).includes("copilot-A"))
    assert.ok(!JSON.stringify(definition).includes("model-gateway"))
  }
  f.cleanup()
})

test("native scoped transforms cannot add unapproved models, credentials or affect another account", () => {
  const access = {id:accessA,models:["gpt-6.2-sol"]}
  let added,updated
  const original = {provider:{id:accessA},models:new Map([[nativeModel.id,nativeModel]])}
  const scope = scopedProviderEditor({
    get:id => id === accessA ? original : undefined,
    add:definition => {added=definition},
    update:(id,callback) => {
      assert.equal(id,accessA)
      updated={id}
      callback(updated)
    },
  },access,"github-copilot")
  assert.equal(scope.get("github-copilot").provider.id,"github-copilot")
  assert.equal(scope.get("github-copilot").models.get(nativeModel.id).providerID,"github-copilot")
  assert.equal(scope.get(accessB),undefined)
  scope.add({info:{id:"github-copilot",settings:{apiKey:"native-key"}},
    models:[nativeModel,{...nativeModel,id:"unapproved"}],sourceConnection:{id:"another-account"}})
  assert.equal(added.info.id,accessA)
  assert.equal(added.info.settings.apiKey,"")
  assert.equal(added.models.length,1)
  assert.equal(added.sourceConnection,undefined)
  scope.update("github-copilot",provider => {provider.integrationID="github-copilot"})
  assert.equal(updated.integrationID,accessA)
  assert.equal(original.provider.id,accessA)
  let calls=0
  const models = scopedModelEditor({
    provider:{get:() => original},
    update:(id,modelID) => {assert.equal(id,accessA);assert.equal(modelID,nativeModel.id);calls++},
  },access,"github-copilot")
  models.update("github-copilot","unapproved",() => {})
  models.update("github-copilot",nativeModel.id,() => {})
  assert.equal(calls,1)
})

test("LiteLLM deployment aliases inherit native metadata and explicit endpoint limits, never guessed budgets", () => {
  const original = {...nativeModel,id:"deployment",providerID:"litellm",
    package:"@opencode/ai/providers/openai-compatible",settings:{baseURL:"https://models.example/v1"}}
  const models = liteLlmModels([original],{data:[{
    model_name:"deployment",litellm_params:{model:"openai/gpt-6.2-sol"},
    model_info:{max_input_tokens:400000,max_output_tokens:64000,
      supports_function_calling:true,supports_vision:true},
  }]},[nativeModel])
  assert.equal(models[0].id,"deployment")
  assert.equal(models[0].modelID,"deployment")
  assert.equal(models[0].providerID,"litellm")
  assert.equal(models[0].package,"@opencode/ai/providers/openai-compatible")
  assert.deepEqual(models[0].limit,{context:400000,input:400000,output:64000})
  assert.equal(models[0].capabilities.tools,true)
  assert.ok(models[0].capabilities.input.includes("image"))
  assert.deepEqual(models[0].variants,nativeModel.variants)
  assert.equal(original.limit.context,628000)
  assert.deepEqual(liteLlmModels([original],{data:[]},[]),[original])
  assert.deepEqual(liteLlmModels([original],{data:[{model_name:"deployment",
    model_info:{max_input_tokens:-1,max_output_tokens:null}}]},[])[0].limit,original.limit)
})

test("native resolver owns OAuth; no refresh token or credential headers leave the broker", async () => {
  let handler, resolved
  const model = structuredClone(nativeModel)
  model.settings.apiKey = "do-not-export"
  model.headers = { Authorization: "do-not-export", "x-api-key": "do-not-export", keep: "yes" }
  await registerNativeAuth({
    provider: { transform: () => {}, reload: async () => {} },
    session: { hook: () => {} },
    rpc: { register: (definition, handlers) => {
      assert.equal(definition.id, "yoloforge.native-auth")
      handler = handlers.resolve
    } },
    integration: { connection: { resolve: async connection => {
      resolved = connection.id
      return { type: "oauth", access: "fresh-access", refresh: "do-not-export",
        expires: Date.now() + 100000, metadata: { accountID: connection.id } }
    } } },
    model: { list: async () => [model, { ...model, providerID: "another" }] },
  }, { define: value => value }, {nativeDefinition,authorizeNativeRequest})
  const result = await handler({ connection: { id: "bound-account" } })
  assert.equal(resolved, "bound-account")
  assert.equal(result.credential.access, "fresh-access")
  assert.equal(result.credential.accountID, "bound-account")
  assert.ok(!JSON.stringify(result).includes("do-not-export"))
  assert.equal(result.models.length, 1)
  assert.deepEqual(result.models[0].limit, nativeModel.limit)
  assert.equal(model.settings.apiKey, "do-not-export", "Never mutate native source metadata")
})

test("native auth readiness is registered without requiring credentials or model discovery", async () => {
  let handlers
  await registerNativeAuth({
    provider:{transform:() => {}},
    session:{hook:() => {}},
    rpc:{register:(definition,value) => {
      assert.equal(definition.methods.ready.output.properties.ready.const,true)
      handlers=value
    }},
  },{define:value => value},{nativeDefinition,authorizeNativeRequest})
  assert.deepEqual(await handlers.ready({}),{ready:true})
})

test("credential status does not depend on model catalog availability", async () => {
  let handler, resolutions = 0, catalogCalls = 0
  await registerNativeAuth({
    provider: { transform: () => {} },
    session: { hook: () => {} },
    rpc: { register: (_, handlers) => { handler = handlers.resolve } },
    integration: { connection: { resolve: async () => {
      resolutions++
      return {type:"oauth",access:"fresh-access",expires:Date.now()+100000,
        refresh:"private-refresh",metadata:{accountID:"account"}}
    } } },
    model: { list: async () => { catalogCalls++; throw new Error("Model catalog unavailable") } },
  }, {define:value => value}, {nativeDefinition,authorizeNativeRequest})
  const input = {connection:{type:"credential",id:"bound-account",label:"OpenAI",method:"oauth"}}
  const result = await handler({...input,authorizationOnly:true})
  assert.equal(result.credential.access,"fresh-access")
  assert.equal(result.credential.accountID,"account")
  assert.equal("refresh" in result.credential,false)
  assert.equal("models" in result,false)
  assert.equal(resolutions,1)
  assert.equal(catalogCalls,0)
  await assert.rejects(handler(input),/Model catalog unavailable/)
})

test("the central Merger binds native aliases without relying on project configuration or a relay", async () => {
  const definitions = new Map(), hooks = new Map()
  let handlers, transform, reloads = 0, resolutions = 0
  await registerNativeAuth({
    rpc: { register: (_, value) => { handlers = value } },
    provider: {
      transform: callback => { transform = callback },
      reload: async () => { reloads++ },
    },
    session: { hook: (name, callback) => hooks.set(name, callback) },
    model: { list: async () => [nativeModel] },
    integration: { connection: { resolve: async connection => {
      resolutions++
      return { type: "oauth", access: `native-${connection.id}`, expires: Date.now() + 100000,
        metadata: { accountID: connection.id } }
    } } },
  }, { define: value => value }, {nativeDefinition,authorizeNativeRequest})
  const binding = {
    access: { id: accessA, name: "A", models: ["gpt-6.2-sol"] },
    connection: { type: "credential", id: "credential-A", label: "A", method: "oauth" },
  }
  await handlers.bind(binding)
  await handlers.bind(binding)
  assert.equal(reloads, 1)
  assert.equal(resolutions, 1)
  transform({ add: value => definitions.set(value.info.id,value) })
  assert.equal(definitions.get(accessA).models[0].settings.transport, "websocket")
  const event = { model: { providerID: accessA }, headers: { "x-session-affinity": "merger" } }
  await hooks.get("model.request")(event)
  assert.equal(event.baseURL, "https://chatgpt.com/backend-api/codex")
  assert.equal(event.headers.authorization, "Bearer native-credential-A")
  assert.equal(event.headers["session-id"], "merger")
  assert.equal(resolutions, 2, "Native OpenCode resolves the credential at dispatch")
})

test("native model registration preserves limits, freeform tools, variants and WebSocket transport", async () => {
  const f = await fixture()
  f.materialize()
  const registered = f.definitions.get(accessA)
  assert.equal(registered.info.package, "@opencode/ai/providers/openai/responses")
  assert.equal(registered.info.integrationID, accessA)
  const model = registered.models[0]
  assert.equal(model.canonical, "openai")
  assert.deepEqual(model.limit, nativeModel.limit)
  assert.deepEqual(model.capabilities, nativeModel.capabilities)
  assert.deepEqual(model.variants, nativeModel.variants)
  assert.equal(model.settings.transport, "websocket")
  assert.equal(model.settings.encoding, "zstd")
  assert.equal(model.settings.apiKey, false)
  assert.ok(!JSON.stringify(registered).includes("model-gateway"))
  f.cleanup()
})

test("Fast remains a selectable native model even when its transport modelID is shared", () => {
  const base = {...structuredClone(nativeModel),id:"sol",modelID:"sol"}
  const fast = {...structuredClone(nativeModel),id:"sol-fast",modelID:"sol",
    name:"Sol Fast",settings:{...nativeModel.settings,serviceTier:"priority"}}
  const definition = nativeDefinition({id:accessA,name:"OpenAI",models:["sol","sol-fast"]},
    {models:[base,fast]})
  assert.deepEqual(definition.models.map(model => model.id),["sol","sol-fast"])
  assert.equal(definition.models[1].modelID,"sol")
  assert.equal(definition.models[1].settings.serviceTier,"priority")
  assert.deepEqual(definition.models[1].variants,fast.variants)
})

test("accounts remain separate; native request headers go directly to ChatGPT without rewriting payloads", async () => {
  const f = await fixture()
  const request = f.hooks.get("model.request")
  for (const [id, account] of [[accessA, "A"], [accessB, "B"]]) {
    const event = { model: { providerID: id }, sessionID: "child", baseURL: "https://project-defined.invalid",
      headers: { "x-session-affinity": "original-parent" }, body: { exact: "untouched" } }
    await request(event)
    assert.equal(event.baseURL, "https://chatgpt.com/backend-api/codex")
    assert.equal(event.headers.authorization, `Bearer access-${account}`)
    assert.equal(event.headers["chatgpt-account-id"], account)
    assert.equal(event.headers["session-id"], "original-parent")
    assert.deepEqual(event.body, { exact: "untouched" })
  }
  assert.equal(f.calls(), 2, "Valid delegated tokens are reused, not requested per model turn")
  const other = { model: { providerID: "claude-agent" }, headers: {}, baseURL: "original" }
  await request(other)
  assert.equal(other.baseURL, "original")
  assert.deepEqual(other.headers, {})
  f.cleanup()
})

test("location startup shares only model metadata; each dispatch needs its own grant", async () => {
  const shared = new Map()
  const options = {shared,scope:"runner-one"}
  const locations = await Promise.all(Array.from({length:44},()=>fixture(options)))
  assert.equal(locations.reduce((n,f)=>n+f.calls(),0),2)
  for (const entry of shared.values()) assert.equal("credential" in await entry.catalog,false)
  const other = await fixture({...options,available:false})
  other.materialize()
  assert.equal(other.definitions.size,2)
  assert.equal(other.calls(),0)
  const event = {model:{providerID:accessA},headers:{},sessionID:"new"}
  await assert.rejects(other.hooks.get("model.request")(event),/authorization unavailable/)
  assert.deepEqual(event.headers,{})
  other.enable()
  await other.hooks.get("model.request")(event)
  assert.equal(event.headers.authorization,"Bearer access-A")
  const revoked=await fixture({...options,valueFor:(account,expires)=>({...value(account,expires),models:[]})})
  const stale={model:{providerID:accessA,id:nativeModel.id},headers:{},sessionID:"stale"}
  await assert.rejects(revoked.hooks.get("model.request")(stale),/no longer available/)
  assert.deepEqual(stale.headers,{})
  const separate=await fixture({...options,scope:"runner-two"})
  assert.equal(separate.calls(),2)
  const expired=await fixture({...options,start:160001})
  assert.equal(expired.calls(),2)
  for (const location of [...locations,other,revoked,separate,expired]) location.cleanup()
})

test("a failed bootstrap does not poison later locations", async () => {
  const options={shared:new Map(),scope:"runner"}
  const failed=await fixture({...options,available:false})
  assert.equal(options.shared.size,0)
  const next=await fixture(options)
  assert.equal(next.calls(),2)
  next.materialize()
  assert.equal(next.definitions.size,2)
  failed.cleanup()
  next.cleanup()
})

test("idle locations do not renew unused credentials; first use refreshes only the requested account", async () => {
  const f = await fixture()
  f.advance(300000)
  await f.tick()
  await f.tick()
  assert.equal(f.calls(), 2)
  const event = { model: { providerID: accessA }, headers: {}, sessionID: "resumed" }
  await f.hooks.get("model.request")(event)
  assert.equal(f.calls(), 3)
  assert.equal(event.headers.authorization, "Bearer access-A")
  f.cleanup()
})

test("authorization refresh is single-flight and never falls back to the inference relay", async () => {
  const f = await fixture()
  f.advance(50000)
  const event = () => ({ model: { providerID: accessA }, headers: {}, sessionID: "same" })
  await Promise.all([f.hooks.get("model.request")(event()), f.hooks.get("model.request")(event())])
  assert.equal(f.calls(), 3)
  f.cleanup()
})

test("temporary authorization failures automatically restore the native provider", async () => {
  const f = await fixture({ available: false })
  f.materialize()
  assert.equal(f.definitions.size, 0)
  await assert.rejects(f.hooks.get("model.request")({
    model: { providerID: accessA }, headers: {}, sessionID: "s",
  }), /authorization unavailable/)
  f.enable()
  await f.tick()
  assert.equal(f.reloads(), 1)
  f.materialize()
  assert.equal(f.definitions.size, 2)
  f.cleanup()
})

test("ChatGPT request limits are handled by native request hooks, unrelated models stay unchanged", async () => {
  const f = await fixture()
  for (const name of ["context", "compaction"]) {
    const native = { model: { providerID: accessA }, options: { maxTokens: 32000, reasoningEffort: "high" } }
    f.hooks.get(name)(native)
    assert.deepEqual(native.options, { reasoningEffort: "high" })
    const other = { model: { providerID: "other" }, options: { maxTokens: 100 } }
    f.hooks.get(name)(other)
    assert.deepEqual(other.options, { maxTokens: 100 })
  }
  f.cleanup()
})
