// Exercise the real pinned provider plugins with in-memory registries and HTTP.
// No server, Factory process, database, user credentials or upstream API call.
import assert from "node:assert/strict"
import { mkdtemp, writeFile, readFile, symlink, rm } from "node:fs/promises"
import os from "node:os"
import path from "node:path"
import { pathToFileURL } from "node:url"
import test from "node:test"

const root = process.env.FACTORY_TEST_OPENCODE_MODULES
const module = file => import(pathToFileURL(path.join(root,file)).href)

for (const providerID of ["google","anthropic","openrouter","litellm","ollama","github-copilot"]) {
  test(`${providerID}: installed native broker, plugin discovery and direct dispatch`, {skip:!root}, async () => {
    const directory = await mkdtemp(path.join(os.tmpdir(),"factory-provider-runtime-"))
    try {
      await writeFile(path.join(directory,"package.json"),'{"type":"module"}')
      await symlink(root,path.join(directory,"node_modules"))
      for (const file of ["native-runtime.js","native-scope.js","native-catalog.js","native-models.js","native-auth.js"]) {
        await writeFile(path.join(directory,file),await readFile(new URL(`../runtime/${file}`,import.meta.url)))
      }
      const {nativePlugin} = await import(pathToFileURL(path.join(directory,"native-runtime.js")).href)
      const {Effect,Stream,Deferred,Schema,SchemaRepresentation,JsonSchema,Layer,Context} = await module("effect/dist/index.js")
      const {AISDKNative} = await module("@opencode/core/dist/aisdk-native.js")
      const {ModelResolver} = await module("@opencode/core/dist/model-resolver.js")
      const Models = await module("@opencode/core/dist/model.js")
      const {Integration} = await module("@opencode/core/dist/integration.js")
      const {AISDK} = await module("@opencode/core/dist/aisdk.js")
      const {Npm} = await module("@opencode/util/dist/npm.js")
      const {FetchHttpClient}=await module("effect/dist/http/index.js")
      const codec = schema => Schema.make(SchemaRepresentation.fromJsonSchemaDocument(
        JsonSchema.fromSchemaDraft2020_12(schema)).ast)
      const Providers = await module("@opencode/core/dist/provider.js")
      const {Model} = await module("@opencode/schema/dist/model.js")
      const id = "factory-test-account"
      const modelID = providerID === "ollama" ? "local" : "gpt-6.2-sol"
      const packageID = ({google:"google",anthropic:"anthropic",openrouter:"openrouter"})[providerID] ??
        "openai-compatible"
      const base = {...Model.Info.default(providerID,modelID),package:`@opencode/ai/providers/${packageID}`}
      const rewrite = (value,provider) => AISDKNative.rewrite(value,{
        builtins:new Set([base.package,value.package].filter(Boolean)),
        specifier:value.package ?? provider.package,providerID:provider.id,
        canonical:provider.canonical,modelID:value.modelID ?? value.id,
      })
      const template = {provider:{id:providerID,name:providerID,activation:"enabled",package:base.package},
        models:new Map([[modelID,base]])}
      const transforms = [], hooks = []
      let records, handlers, ready, discoveries = 0, requiredCacheKeys = 0, phase="initial"
      const cacheKeys = []
      let rebuilds = 0
      const rebuild = () => {
        rebuilds++
        records = new Map([[providerID,structuredClone(template)]])
        for (const callback of transforms) callback(editor)
        for (const {provider,models} of records.values()) {
          for (const model of models.values()) AISDKNative.mergeOverlay(provider.settings,model.settings)
        }
      }
      const editor = {
        get:id => records.get(id),
        list:() => [...records.values()],
        add:({info,models}) => records.set(info.id,{provider:info,models:new Map(models.map(model => [model.id,model]))}),
        update:(id,callback) => {
          const item=records.get(id)
          if(item) {callback(item.provider);rewrite(item.provider,item.provider)}
        },
        remove:id => records.delete(id),
        models:{
          remove:(id,modelID) => records.get(id)?.models.delete(modelID),
          update:(id,modelID,callback) => {
            const item=records.get(id)
            if (!item) return
            const model=item.models.get(modelID) ?? Model.Info.default(id,modelID)
            callback(model)
            rewrite(model,item.provider)
            item.models.set(modelID,model)
          },
        },
      }
      const modelEditor = {
        provider:editor,
        list:id => [...records.get(id)?.models.values() ?? []],
        get:(id,modelID) => records.get(id)?.models.get(modelID),
        update:editor.models.update,
        remove:editor.models.remove,
      }
      rebuild()
      const registration = callback => Effect.acquireRelease(Effect.sync(() => {
        transforms.push(callback)
        rebuild()
        return {dispose:Effect.sync(() => {
          const index=transforms.indexOf(callback)
          if (index >= 0) transforms.splice(index,1)
          rebuild()
        })}
      }),registration => registration.dispose)
      const credential = providerID === "github-copilot"
        ? {type:"oauth",refresh:"github-device-token",access:"github-device-token",expires:0,metadata:{}}
        : {type:"key",key:providerID === "ollama" ? "" : "account-key"}
      const ctx = {
        options:{},app:{name:"cli",version:"2.4.1",channel:"latest"},
        location:{directory},
        integration:{connection:{
          resolve:() => Effect.succeed(credential),
        },reload:() => Effect.void},
        provider:{
          transform:registration,
          get:({providerID}) => Effect.succeed({data:records.get(providerID)?.provider}),
          reload:() => Effect.gen(function* () {
            rebuild()
            const model = records.get(id)?.models.get(modelID)
            if (model?.limit.context === 131072 && ready && cacheKeys.length >= requiredCacheKeys) {
              yield* Deferred.succeed(ready,undefined)
            }
          }),
        },
        model:{
          list:() => Effect.succeed({data:[...records.values()].flatMap(item =>
            [...item.models.values()].map(model => ({...model,settings:{...item.provider.settings,...model.settings}})))}),
          transform:callback => registration(() => callback(modelEditor)),
        },
        session:{
          hook:(name,callback,options) => Effect.acquireRelease(Effect.sync(() => {
            const hook={name,callback,options}
            hooks.push(hook)
            return {dispose:Effect.sync(() => {
              const index=hooks.indexOf(hook)
              if (index >= 0) hooks.splice(index,1)
            })}
          }),registration => registration.dispose),
          get:({sessionID}) => Effect.succeed({id:sessionID,parentID:"parent-session"}),
        },
        event:{subscribe:() => Stream.never},
        rpc:{register:(definition,value) => Effect.sync(() => {
          handlers=Object.fromEntries(Object.entries(value).map(([name,handler]) => [name,input =>
            Schema.decodeUnknownEffect(codec(definition.methods[name].input))(input).pipe(
              Effect.flatMap(handler),
              Effect.flatMap(Schema.decodeUnknownEffect(codec(definition.methods[name].output))),
            )]))
          return {dispose:Effect.void}
        })},
      }
      const remote = new Map([[modelID,{id:modelID,name:modelID,version:"1",model_picker_enabled:true,
        capabilities:{family:"gpt",limits:{max_context_window_tokens:131072,
          max_prompt_tokens:120000,max_output_tokens:32000},supports:{tool_calls:true}},
        supported_endpoints:["/responses"]}]])
      const program = Effect.gen(function* () {
        ready = yield* Deferred.make()
        yield* nativePlugin("broker").effect(ctx)
        const request = {access:{id,name:"Bound account",models:[modelID]},
          connection:{type:"credential",id:"central-credential",label:"Account",
            method:providerID === "github-copilot" ? "oauth" : "key"},
          providerID,...providerID === "ollama" ? {endpoint:"http://127.0.0.1:11434/v1"} : {},
          ...providerID === "litellm" ? {endpoint:"https://models.example/v1"} : {},
        }
        const {access,...authorization} = request
        const beforeResolve = rebuilds
        const snapshot = yield* handlers.resolve({...authorization,models:access.models})
        assert.equal(rebuilds,beforeResolve,"read-only credential resolution must not rebuild providers")
        assert.equal(snapshot.provider.id,providerID)
        assert.equal(snapshot.models.length,1)
        assert.equal(snapshot.credential.refresh,undefined)
        assert.equal(providerID === "github-copilot" ? snapshot.credential.access : snapshot.credential.key,
          providerID === "github-copilot" ? "github-device-token" : providerID === "ollama" ? "" : "account-key")
        yield* handlers.bind(request)
        if (["ollama","github-copilot"].includes(providerID)) {
          yield* Deferred.await(ready).pipe(Effect.timeout("2 seconds"))
          const discovered = records.get(id).models.get(modelID)
          assert.equal(discovered.limit.context,131072)
          assert.equal(discovered.capabilities.tools,true)
          if (providerID === "ollama") {
            assert.ok(discovered.capabilities.input.includes("image"))
            assert.equal(discoveries,2,"Native Ollama calls /api/tags and /api/show")
          } else {
            assert.equal(discovered.limit.input,120000)
            assert.equal(discovered.limit.output,32000)
            const {routeFor} = yield* Effect.promise(() => module("@opencode/core/dist/github-copilot/models.js"))
            assert.equal(discovered.package,routeFor(modelID,"responses","https://api.githubcopilot.com").package)
          }
        }
        const model = records.get(id).models.get(modelID)
        const event = {model:{providerID:id,id:modelID},sessionID:"session",kind:"primary",
          headers:{"x-session-affinity":"parent-session"},baseURL:model.settings.baseURL}
        for (const hook of hooks.filter(hook => hook.name === "model.request")) {
          yield* hook.callback(event)
        }
        assert.ok(!event.baseURL.includes("model-gateway"))
         const resolverContext = yield* Layer.build(ModelResolver.layer.pipe(Layer.provide(Layer.mergeAll(
           Layer.succeed(Providers.Service,{get:() => Effect.succeed(records.get(id).provider)}),
           Layer.succeed(Models.Service,{}),
           Layer.succeed(Integration.Service,{connection:{active:() => Effect.succeed(undefined)}}),
           Layer.succeed(AISDK.Service,{}),
           Layer.succeed(Npm.Service,{}),
         ))))
         const resolved = yield* Context.get(resolverContext,ModelResolver.Service).resolveModel({
           ...model,package:model.package ?? records.get(id).provider.package,
           canonical:model.canonical ?? records.get(id).provider.canonical,
         })
         const runtime = resolved.model
        const nativeHeaders = yield* runtime.route.auth.apply({headers:event.headers})
        assert.deepEqual(nativeHeaders,event.headers,
          "Native transport must preserve bound dispatch auth, not select a global account")
        const headers = new Headers(event.headers)
        if (providerID === "github-copilot") {
          assert.equal(headers.get("X-Interaction-Type"),"conversation-subagent")
          const nativeRequest = new Request(`${event.baseURL}/responses`,{method:"POST",headers,
            body:JSON.stringify({input:[{role:"user",content:[{type:"input_image",image_url:"https://image.test"}]}]})})
          const http = {...event,request:nativeRequest}
          for (const hook of hooks.filter(hook => hook.name === "http.request")) yield* hook.callback(http)
          assert.equal(http.request.headers.get("authorization"),"Bearer github-device-token")
          assert.equal(http.request.headers.get("Openai-Intent"),"conversation-edits")
          assert.equal(http.request.headers.get("Copilot-Vision-Request"),"true")
          assert.equal(http.request.headers.get("x-initiator"),"agent")
          const previousKeys = new Set(cacheKeys)
          phase="rebind"
          ready = yield* Deferred.make()
          requiredCacheKeys = cacheKeys.length + 2
          credential.refresh = "second-account-token"
          credential.access = "second-account-token"
          yield* handlers.bind({...request,connection:{...request.connection,id:"replacement-credential"}})
          yield* Deferred.await(ready).pipe(Effect.timeout("2 seconds"))
          assert.ok(cacheKeys.some(key => !previousKeys.has(key)),
            "Rebinding an alias must not reuse the previous account's discovery cache")
          const rebound = {...event,headers:{}}
          for (const hook of hooks.filter(hook => hook.name === "model.request")) yield* hook.callback(rebound)
          assert.equal(rebound.headers.authorization,"Bearer second-account-token")
          assert.equal(hooks.filter(hook => hook.name === "http.request").length,1,
            "The previous account's native hook scope is disposed")
        } else if (providerID === "google") assert.equal(headers.get("x-goog-api-key"),"account-key")
        else if (providerID === "anthropic") assert.equal(headers.get("x-api-key"),"account-key")
        else if (providerID !== "ollama") assert.equal(headers.get("authorization"),"Bearer account-key")
      }).pipe(
        Effect.provideService(FetchHttpClient.Fetch,(input,init)=>globalThis.fetch(input,init)),
        Effect.scoped,
      )
      // Match the real external plugin host: Scope only, no private Core
      // services. Intercept discovery HTTP itself, not the native service API.
      const originalFetch = globalThis.fetch
      globalThis.fetch = async (input,init) => {
        const url=String(input instanceof Request ? input.url : input)
        const headers=new Headers(init?.headers ?? (input instanceof Request ? input.headers : {}))
        if (url.endsWith("/model/info")) return new Response("",{status:403})
        if (url.endsWith("/user")) {
          cacheKeys.push(`${url}:${headers.get("authorization")}`)
          return Response.json({endpoints:{api:"https://api.githubcopilot.com"}})
        }
        if (url.endsWith("/models")) {
          cacheKeys.push(`${url}:${headers.get("authorization")}`)
          return Response.json({data:[...remote.values()]})
        }
        const details={format:"gguf",family:"llama",parameter_size:"8b",quantization_level:"Q4"}
        if (url.endsWith("/api/tags")) {
          discoveries++
          return Response.json({models:[{name:"local",model:"local",modified_at:"2026-01-01",
            size:1,digest:"digest",details}]})
        }
        if (url.endsWith("/api/show")) {
          discoveries++
          return Response.json({details,capabilities:["completion","tools","vision"],
            model_info:{"llama.context_length":131072}})
        }
        throw new Error("Unexpected test HTTP destination")
      }
      try { await Effect.runPromise(program) } catch(error) {
        console.error("Native test diagnostics",{providerID,phase,discoveries,discoveryReads:cacheKeys.length,
          model:records.get(id)?.models.get(modelID)?.limit})
        throw error
      } finally { globalThis.fetch=originalFetch }
    } finally { await rm(directory,{recursive:true,force:true}) }
  })
}
