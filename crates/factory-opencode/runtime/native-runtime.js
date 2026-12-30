import { Effect, Exit, Scope } from "effect"
import { createHash } from "node:crypto"
import { define } from "@opencode/plugin/effect/plugin"
import { Rpc } from "@opencode/plugin/rpc"
import { Model } from "@opencode/schema/model"
import * as Providers from "@opencode/core/provider"
import * as Credentials from "@opencode/core/credential"
import * as Config from "@opencode/core/config"
import * as Bus from "@opencode/core/bus"
import * as Cache from "@opencode/core/shared-cache"
import { FetchHttpClient } from "effect/http"
import { GithubCopilotPlugin, copilotBaseURL } from "@opencode/core/plugin/provider/github-copilot"
import { make as makeOllama } from "@opencode/core/plugin/provider/ollama"
import { nativeDefinition, authorizeNativeRequest, registerNativeModels } from "./native-models.js"
import { registerNativeAuth } from "./native-auth.js"
import { scopedProviderEditor, scopedModelEditor } from "./native-scope.js"
import { liteLlmModels } from "./native-catalog.js"

const packages = {
  openai:"@opencode/ai/providers/openai/responses",
  google:"@opencode/ai/providers/google",
  anthropic:"@opencode/ai/providers/anthropic",
  openrouter:"@opencode/ai/providers/openrouter",
  litellm:"@opencode/ai/providers/openai-compatible",
  ollama:"@opencode/ai/providers/openai-compatible",
  "github-copilot":"@opencode/ai/providers/openai-compatible",
}

// One isolated server loads the plugin in many project locations.
const definitions = new Map()

export function nativePlugin(mode) {
  return define({id:`yoloforge.native-${mode === "broker" ? "auth" : "models"}`,
    effect: ctx => Effect.gen(function* () {
      const context = yield* Effect.context()
      const run = Effect.runPromiseWith(context)
      // External plugin activation deliberately contains only Scope/logging.
      // Public ctx methods already capture their native services. Never read
      // private Core services from the external plugin's Effect context.
      const activated = new Map()
      yield* Effect.addFinalizer(() => Effect.all([...activated.values()]
        .map(item => Scope.close(item.scope,Exit.succeed(undefined)))))

      const pctx = {
        options:ctx.options,
        provider:{
          transform: async callback => {
            const registration = await run(ctx.provider.transform(callback))
            return {dispose:() => run(registration.dispose)}
          },
          reload:() => run(ctx.provider.reload()),
        },
        model:{list:async () => (await run(ctx.model.list())).data},
        integration:{connection:{resolve:connection => run(ctx.integration.connection.resolve(connection))}},
        rpc:{register:(definition, handlers) => run(ctx.rpc.register(definition,
          Object.fromEntries(Object.entries(handlers).map(([name,handler]) =>
            [name,input => Effect.tryPromise(async () => handler(input))]))))},
        session:{hook:(name, callback) => run(ctx.session.hook(name,
          event => Effect.tryPromise(async () => callback(event))))},
      }

      // Observe the broker's existing transform before it adds account aliases.
      // Registering and disposing a transform per RPC rebuilds every provider twice.
      let providers = new Map()
      function observeCatalog(editor) {
        providers = new Map(editor.list().map(item => [item.provider.id,item]))
      }

      async function catalog(providerID, ids, endpoint, credential) {
        if (!(providerID in packages)) throw new Error("Unsupported native provider")
        const available = (await pctx.model.list()).filter(model => model.providerID === providerID)
        const template = providers.get(providerID)
        const known = new Map([...template?.models.values() ?? [],...available].map(model => [model.id,model]))
        const info = structuredClone(template?.provider ?? {id:providerID,name:providerID,activation:"enabled"})
        info.package ||= packages[providerID]
        info.settings = {...info.settings,apiKey:"",...endpoint ? {baseURL:endpoint} : {}}
        if (providerID === "github-copilot") info.settings.baseURL = copilotBaseURL(credential?.metadata)
        const module = await import(packages[providerID])
        // Resolve native default endpoints instead of maintaining another URL table.
        info.settings.baseURL ??= module.model(ids[0] ?? "model",info.settings).route.endpoint.baseURL
        let models = ids.map(id => ({
          ...Model.Info.default(providerID,id),...structuredClone(known.get(id) ?? {}),
          id,providerID,enabled:true,
          package:known.get(id)?.package ?? info.package,
          settings:{...info.settings,...known.get(id)?.settings,
            ...endpoint ? {baseURL:endpoint} : {},apiKey:""},
          headers:{...info.headers,...known.get(id)?.headers},
        }))
        if (providerID === "litellm" && endpoint) {
          const templates = [...providers.values()].flatMap(item => [...item.models.values()])
          try {
            const response = await fetch(`${endpoint.replace(/\/v1\/?$/u,"")}/model/info`,{
              headers:credential?.key ? {authorization:`Bearer ${credential.key}`} : {},
              redirect:"error",signal:AbortSignal.timeout(5_000),
            })
            if (response.ok) {
              const text = await response.text()
              if (text.length <= 2 * 1024 * 1024) models = liteLlmModels(models,JSON.parse(text),templates)
            }
          } catch { /* Optional metadata endpoint; native catalog remains usable. */ }
        }
        return {provider:info,models}
      }

      async function activateNative(access, value, resolve) {
        const canonical = value.provider?.id ?? "openai"
        if (!["github-copilot","ollama"].includes(canonical)) return
        const identity = createHash("sha256").update(value.credential.access ?? value.credential.key ?? "").digest("hex")
        const signature = JSON.stringify([canonical,value.provider?.settings?.baseURL,access.models,identity])
        const old = activated.get(access.id)
        if (old?.signature === signature) return
        if (old) await run(Scope.close(old.scope,Exit.succeed(undefined)))
        const scope = await run(Scope.make())
        activated.set(access.id,{signature,scope})
        const connection = {type:"credential",id:`${access.id}:${identity}`,label:access.name ?? access.id,
          method:canonical === "github-copilot" ? "oauth" : "key"}
        const current = () => Effect.tryPromise(async () => {
          const snapshot = await resolve()
          const credential = snapshot.credential
          return canonical === "github-copilot"
            ? {type:"oauth",access:credential.access,refresh:credential.access,expires:0,
              methodID:"device",metadata:credential.metadata ?? {}}
            : {type:"key",key:credential.key,metadata:{}}
        })
        const native = {
          ...ctx,
          integration:{...ctx.integration,
            transform:() => Effect.succeed({dispose:Effect.void}),
            connection:{...ctx.integration.connection,
              active:() => Effect.succeed(connection),resolve:() => current()}},
          provider:{...ctx.provider,
            get:() => ctx.provider.get({providerID:access.id}),
             transform:callback => ctx.provider.transform(editor => {
               callback(scopedProviderEditor(editor,access,canonical))
               // update() runs the legacy settings rewrite. Re-add the native
               // definition afterwards so false survives for every protocol,
               // including Copilot's openai-compatible/responses transport.
               const record = editor.get(access.id)
               if (record) editor.add({
                 info:{...record.provider,settings:{...record.provider.settings,apiKey:false}},
                 models:[...record.models.values()].map(model =>
                   ({...model,settings:{...model.settings,apiKey:false}})),
               })
             })},
          model:{...ctx.model,
             transform:callback => ctx.model.transform(editor => {
               callback(scopedModelEditor(editor,access,canonical))
               // list() yields mutable drafts without update()'s rewrite.
               for (const model of editor.list(access.id)) {
                 model.settings = {...model.settings,apiKey:false}
               }
             })},
          session:{...ctx.session,hook:(name,callback) =>
            ctx.session.hook(name,event => {
              const view = {...event,model:{...event.model,providerID:canonical}}
              return callback(view).pipe(Effect.map(() => {
                Object.assign(event,view)
                if (event.model) event.model = {...event.model,providerID:access.id}
              }))
            },{providerID:access.id})},
        }
        const plugin = canonical === "ollama"
          ? makeOllama(value.provider.settings.baseURL.replace(/\/v1\/?$/u,""))
          : GithubCopilotPlugin
        try { await run(plugin.effect(native).pipe(
          // Narrow, account-bound facades for unchanged built-in plugins.
          // No global credential selection, private service lookup or writes.
          Effect.provideService(Providers.Service,{
            get:() => ctx.provider.get({providerID:access.id}).pipe(Effect.map(result => result.data))}),
          Effect.provideService(Credentials.Service,{
            get:() => current().pipe(Effect.map(value => ({id:access.id,value})))}),
          Effect.provideService(Config.Service,{entries:() => Effect.succeed([])}),
          Effect.provideService(Bus.Service,{subscribe:event => ctx.event.subscribe({types:[event.type]})}),
          // Native plugins own their periodic discovery. Their loader is used
          // directly; no access to the host's private global cache is needed.
          Effect.provideService(Cache.Service,{get:input => input.load}),
          Effect.provide(FetchHttpClient.layer),
          Effect.provideService(FetchHttpClient.RequestInit,{redirect:"manual"}),
          Effect.provideService(Scope.Scope,scope),
        )) } catch (error) {
          activated.delete(access.id)
          await run(Scope.close(scope,Exit.succeed(undefined)))
          throw error
        }
      }

      const cleanup = yield* Effect.tryPromise(() => mode === "broker"
        ? registerNativeAuth(pctx,Rpc,{nativeDefinition,authorizeNativeRequest,catalog,observeCatalog,activateNative})
        : registerNativeModels(pctx,{activateNative,definitions,
            scope:createHash("sha256").update(JSON.stringify([pctx.options.factory,pctx.options.key])).digest("hex")}))
      if (cleanup) yield* Effect.addFinalizer(() => Effect.sync(cleanup))
    }),
  })
}
