// Host-side bridge: native OpenCode packages send directly to the provider.
export function nativeDefinition(access, value) {
  const allowed = new Set(access.models)
  const provider = value.provider ?? {id:"openai",package:"@opencode/ai/providers/openai/responses"}
  const canonical = provider.id
  return { info: {
    ...structuredClone(provider),
    id: access.id, name: access.name ?? access.id, canonical,
    // Canonical identity selects the native runtime, never the active central
    // OpenAI account. Only the bound dispatch hook supplies authorization.
    integrationID: access.id,
    activation: "enabled",
    // editor.add accepts native settings without the config compatibility
    // rewrite. Keep transport auth disabled; the bound hook supplies it.
    settings: { ...provider.settings, apiKey: false },
  }, models: value.models.filter(model => allowed.has(model.id)).map(model => ({
    ...structuredClone(model), providerID: access.id, canonical: model.canonical ?? canonical,
    // Wait for native /api/show discovery rather than starting an intent with
    // a fabricated tool capability or context window for a local model.
    ...canonical === "ollama" ? {enabled:false} : {},
    settings: { ...model.settings, apiKey: false },
  })) }
}

export function authorizeNativeRequest(event, credential, value) {
  for (const header of Object.keys(event.headers)) {
    if (["authorization","x-api-key","x-goog-api-key"].includes(header.toLowerCase())) {
      delete event.headers[header]
    }
  }
  const canonical = value?.provider?.id ?? "openai"
  if (canonical !== "openai") {
    const model = value.models.find(model => model.id === event.model.id)
    const endpoint = model?.settings?.baseURL ?? value.provider.settings?.baseURL
    if (!endpoint) throw new Error("Native provider endpoint is missing")
    if (canonical === "github-copilot") {
      // The native Copilot plugin selects the protocol-specific path and can
      // discover a regional endpoint. Never replace that route with /responses.
      const url = new URL(event.baseURL)
      if (url.protocol !== "https:" || !url.hostname.endsWith(".githubcopilot.com") ||
          url.username || url.password) throw new Error("Invalid native Copilot endpoint")
    } else {
      event.baseURL = endpoint
    }
    if (canonical === "google") event.headers["x-goog-api-key"] = credential.key
    else if (canonical === "anthropic") event.headers["x-api-key"] = credential.key
    else if (credential.key || credential.access) {
      event.headers.authorization = `Bearer ${credential.key ?? credential.access}`
    }
    return
  }
  event.baseURL = "https://chatgpt.com/backend-api/codex"
  event.headers.authorization = `Bearer ${credential.access}`
  event.headers["chatgpt-account-id"] = credential.accountID
  event.headers["session-id"] = event.headers["x-session-affinity"] ?? event.headers["X-Session-Id"] ?? event.sessionID
  event.headers.originator = "opencode"
  event.headers["x-codex-beta-features"] = "remote_compaction_v2"
}

export async function registerNativeModels(ctx, { request = fetch, now = Date.now,
  every = setInterval, cancel = clearInterval, activateNative = async () => {},
  definitions, scope,
} = {}) {
  const { factory, key, accesses = [] } = ctx.options
  const base = new URL(factory)
  if (base.protocol !== "https:" &&
      !(base.protocol === "http:" && ["localhost", "127.0.0.1", "[::1]"].includes(base.hostname))) {
    throw new Error("Native authorization requires HTTPS or a loopback tunnel")
  }
  const snapshots = new Map(), pending = new Map()
  let registered = false
  async function snapshot(id, fresh = false) {
    const old = snapshots.get(id)
    if (!fresh && old?.credential?.expires > now() + 60_000) return old
    if (pending.has(id)) return pending.get(id)
    const loading = (async () => {
      const response = await request(`${factory.replace(/\/$/u, "")}/v1/model-access/${id}/native`, {
        headers: { authorization: `Bearer ${key}` }, redirect: "error", signal: AbortSignal.timeout(15_000),
      })
      if (!response.ok) throw new Error("Factory native provider authorization unavailable")
      const text = await response.text()
      if (new TextEncoder().encode(text).length > 2 * 1024 * 1024) throw new Error("Native model metadata exceeds budget")
      const value = JSON.parse(text)
      const canonical = value.provider?.id ?? "openai"
      const credential = value.credential
      if (!credential || credential.expires <= now() || !Array.isArray(value.models) ||
          "refresh" in credential ||
          (canonical === "openai" && (!credential.access || !credential.accountID)) ||
          (canonical === "github-copilot" && !credential.access) ||
          (!["openai","github-copilot"].includes(canonical) && typeof credential.key !== "string")) {
        throw new Error("Invalid native provider authorization")
      }
      snapshots.set(id, value)
      if (registered) {
        try {
          await activateNative(accesses.find(access => access.id === id),value,() => snapshot(id))
        } catch (error) {
          snapshots.delete(id)
          throw error
        }
      }
      if (registered && old && JSON.stringify([old.provider,old.models]) !==
          JSON.stringify([value.provider,value.models])) await ctx.provider.reload()
      return value
    })()
    pending.set(id, loading)
    try { return await loading } finally { pending.delete(id) }
  }
  // Share only the sanitized catalog during location startup. Each location
  // resolves its own authorization before dispatch. Copilot and Ollama need
  // their credentials even during native discovery.
  async function bootstrap(access) {
    if (!definitions || !scope || !/^factory-(openai|google|anthropic|openrouter)-/u.test(access.id)) {
      return snapshot(access.id)
    }
    const identity = JSON.stringify([scope,access.id,access.models])
    const previous = definitions.get(identity)
    if (previous && previous.until > now()) {
      snapshots.set(access.id,structuredClone(await previous.catalog))
      return
    }
    for (const [id,entry] of definitions) if (entry.until <= now()) definitions.delete(id)
    if (definitions.size >= 128) return snapshot(access.id)
    const entry = {until:now()+60_000, catalog:snapshot(access.id).then(({provider,models}) =>
      structuredClone({provider,models}))}
    definitions.set(identity,entry)
    try { await entry.catalog } catch (error) {
      if (definitions.get(identity) === entry) definitions.delete(identity)
      throw error
    }
  }
  // Loading an unavailable account must not disable unrelated providers.
  await Promise.all(accesses.map(async access => {
    try { await bootstrap(access) } catch { /* Requests retry before dispatch. */ }
  }))
  await ctx.provider.transform(editor => {
    for (const access of accesses) {
      const value = snapshots.get(access.id)
      if (!value) {
        editor.remove(access.id)
        continue
      }
      editor.add(nativeDefinition(access,value))
    }
  })
  registered = true
  for (const access of accesses) {
    const value = snapshots.get(access.id)
    if (value?.credential) await activateNative(access,value,() => snapshot(access.id))
  }
  const ids = new Set(accesses.map(access => access.id))
  await ctx.session.hook("model.request", async event => {
    if (!ids.has(event.model.providerID)) return
    const value = await snapshot(event.model.providerID)
    if (event.model.id && !value.models.some(model => model.id === event.model.id)) {
      throw new Error("Requested model is no longer available for this Factory access")
    }
    // Refuse to send delegated credentials to project-defined endpoints.
    // Use OpenCode's own session affinity, including forks and subagents.
    authorizeNativeRequest(event,value.credential,value)
  })
  // Match native ChatGPT's unlimited generation request; OpenAI rejects this
  // API field. This is a request option hook, never a body-rewriting relay.
  for (const kind of ["context", "compaction"]) {
    await ctx.session.hook(kind, event => {
      if (ids.has(event.model.providerID) &&
          (snapshots.get(event.model.providerID)?.provider?.id ?? "openai") === "openai") {
        delete event.options.maxTokens
      }
    })
  }
  // Each OpenCode location owns this hook. Renewing healthy credentials on a
  // timer would contact every provider for every idle location. model.request
  // and native discovery already resolve the credential before using it.
  // Only retry missing definitions, so a failed sign-in can recover by itself.
  const timer = every(async () => {
    let restored = false
    await Promise.all(accesses.map(async access => {
      if (snapshots.has(access.id)) return
      try {
        await snapshot(access.id)
        restored = true
      } catch { /* Retry on the next tick. */ }
    }))
    if (restored) await ctx.provider.reload()
  }, 30_000)
  timer?.unref?.()
  return () => cancel(timer)
}
