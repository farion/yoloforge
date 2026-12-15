import { Effect, Exit, Scope } from "effect"
import { createHash } from "node:crypto"
import { define } from "@opencode/plugin/effect/plugin"
import { Rpc } from "@opencode/plugin/rpc"
import { Model } from "@opencode/schema/model"
import * as Providers from "@opencode/core/provider"
import * as Credentials from "@opencode/core/credential"
import * as Config from "@opencode/core/config"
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

export function nativePlugin(mode) {
  return define({id:`yoloforge.native-${mode === "broker" ? "auth" : "models"}`,
    effect: ctx => Effect.gen(function* () {
      const context = yield* Effect.context()
      const run = Effect.runPromiseWith(context)
      const providerService = yield* Providers.Service
      const credentialService = yield* Credentials.Service
      const configService = yield* Config.Service
      const activated = new Map()
      yield* Effect.addFinalizer(() => Effect.all([...activated.values()]
        .map(item => Scope.close(item.scope,Exit.succeed(undefined)))))

      const pctx = {
        options:ctx.options,
        provider:{
          transform: async callback => {
            const registration = await run(ctx.provider.transform(callback))
            return {dispose:() => run(registration.dispose())}
          },
          reload:() => run(ctx.provider.reload()),
        },
        model:{list:() => run(ctx.model.list())},
        integration:{connection:{resolve:connection => run(ctx.integration.connection.resolve(connection))}},
        rpc:{register:(definition, handlers) => run(ctx.rpc.register(definition,
          Object.fromEntries(Object.entries(handlers).map(([name,handler]) =>
            [name,input => Effect.tryPromise(() => handler(input))]))))},
        session:{hook:(name, callback) => run(ctx.session.hook(name,
          event => Effect.tryPromise(() => callback(event))))},
      }

      async function catalog(providerID, ids, endpoint, credential) {
        if (!(providerID in packages)) throw new Error("Unsupported native provider")
        let template, templates = []
        const registration = await pctx.provider.transform(editor => {
          template = editor.get(providerID)
          if (providerID === "litellm") templates = editor.list().flatMap(item => [...item.models.values()])
        })
        await registration.dispose()
        const available = (await pctx.model.list()).filter(model => model.providerID === providerID)
        const known = new Map([...template?.models.values() ?? [],...available].map(model => [model.id,model]))
        const info = structuredClone(template?.provider ?? {id:providerID,name:providerID,activation:"enabled"})
        info.package ||= packages[providerID]
        info.settings = {...info.settings,apiKey:false,...endpoint ? {baseURL:endpoint} : {}}
        if (providerID === "github-copilot") info.settings.baseURL = copilotBaseURL(credential?.metadata)
        const module = await import(packages[providerID])
        // Resolve native default endpoints instead of maintaining another URL table.
        info.settings.baseURL ??= module.model(ids[0] ?? "model",info.settings).route.endpoint.baseURL
        let models = ids.map(id => ({
          ...Model.Info.default(providerID,id),...structuredClone(known.get(id) ?? {}),
          id,providerID,
          package:known.get(id)?.package ?? info.package,
          settings:{...info.settings,...known.get(id)?.settings,
            ...endpoint ? {baseURL:endpoint} : {},apiKey:false},
          headers:{...info.headers,...known.get(id)?.headers},
        }))
        if (providerID === "litellm" && endpoint) {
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
            transform:() => Effect.succeed({dispose:() => Effect.void}),
            connection:{...ctx.integration.connection,
              active:() => Effect.succeed(connection),resolve:() => current()}},
          provider:{...ctx.provider,
            get:() => ctx.provider.get({providerID:access.id}),
            transform:callback => ctx.provider.transform(editor =>
              callback(scopedProviderEditor(editor,access,canonical)))},
          model:{...ctx.model,
            transform:callback => ctx.model.transform(editor =>
              callback(scopedModelEditor(editor,access,canonical)))},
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
          Effect.provideService(Providers.Service,{...providerService,
            get:() => providerService.get(access.id)}),
          Effect.provideService(Credentials.Service,{...credentialService,
            get:() => current().pipe(Effect.map(value => ({id:access.id,value})))}),
          Effect.provideService(Config.Service,{...configService,entries:() => Effect.succeed([])}),
          Effect.provideService(Scope.Scope,scope),
        )) } catch (error) {
          activated.delete(access.id)
          await run(Scope.close(scope,Exit.succeed(undefined)))
          throw error
        }
      }

      const cleanup = yield* Effect.tryPromise(() => mode === "broker"
        ? registerNativeAuth(pctx,Rpc,{nativeDefinition,authorizeNativeRequest,catalog,activateNative})
        : registerNativeModels(pctx,{activateNative}))
      if (cleanup) yield* Effect.addFinalizer(() => Effect.sync(cleanup))
    }),
  })
}
