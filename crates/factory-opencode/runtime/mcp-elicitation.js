// Keep MCP user forms with their RPC owner, including legacy transports
// without request-origin metadata, instead of publishing them as "global".
import { Form } from "@opencode/core/form";
import { McpPool } from "@opencode/core/mcp/pool";
import { Context, Effect, Layer, Option, Semaphore } from "effect";

class McpSession extends Context.Service("yoloforge/McpElicitationSession") {}

export const wrapMcpForms = native => ({
  ...native,
  ask: input => Effect.gen(function* () {
    const owner = yield* Effect.serviceOption(McpSession);
    if (input.sessionID !== "global" || input.metadata?.kind !== "mcp-elicitation" || Option.isNone(owner))
      return yield* native.ask(input);
    return yield* native.ask({...input,sessionID:owner.value});
  }),
});

// The pinned MCP SDK does not expose RPC origins for incoming legacy
// elicitations. Keep one request at a time on each physical connection, not
// one request per workspace: several locations can share the same client.
// The active callback is consequently the connection's sole RPC owner.
const clients = new WeakMap();
const requests = new WeakMap();
const clientState = client => {
  let state = clients.get(client);
  if (!state) clients.set(client, state = {lock:Semaphore.makeUnsafe(1)});
  return state;
};

export const wrapMcpPool = native => ({
  ...native,
  connection: input => {
    const original = input.elicitation?.create;
    let connection;
    const dispatch = event => Effect.suspend(() => {
      const existing = event.signal && requests.get(event.signal);
      if (existing) return existing;
      const owner = connection.client && clientState(connection.client).active;
      if (!owner) return original(event);
      // Native pooling races all location callbacks for the same incoming
      // request. Publish exactly one form in the owning location.
      if (!event.signal) return owner(event);
      let request = requests.get(event.signal);
      if (!request) {
        request = Effect.runSync(Effect.cached(owner(event)));
        requests.set(event.signal,request);
      }
      return request;
    });
    connection = native.connection({...input, ...original ? {
      elicitation:{...input.elicitation,create:dispatch},
    } : {}});
    const bind = client => {
      const invoke = (method,request) => {
        const session = request.sessionID;
        if (!original) return client[method](request);
        const create = request.elicitation ?? input.elicitation.create;
        const owner = event => !session || session === "global" ? create(event)
          : create(event).pipe(Effect.provideService(McpSession,session));
        return Effect.suspend(() => {
          const state = clientState(connection.client ?? client);
          return Effect.acquireUseRelease(
            Effect.sync(() => {state.active = owner;}),
            () => client[method]({...request,elicitation:owner}),
            () => Effect.sync(() => {state.active = undefined;}),
          ).pipe(state.lock.withPermit);
        });
      };
      return {...client,...Object.fromEntries(["callTool","prompt","readResource"]
        .filter(method => typeof client[method] === "function")
        .map(method => [method,request => invoke(method,request)]))};
    };
    // Keep the native client's identity in recovery/catalog operations. Only
    // the request callback gets a facade, including after a reconnect or when
    // several locations share a pooled connection.
    return new Proxy(connection, {
      get: (target,key) => key === "recovering"
        ? (client,run) => target.recovering(client,real => run(bind(real)))
        : Reflect.get(target,key,target),
    });
  },
});

const decorate = (node, service, wrap) => node.replace(node.mapLayer(layer =>
  Layer.effect(service,Effect.map(service,wrap)).pipe(Layer.provide(layer))));

export const mcpElicitationOverrides = [
  decorate(McpPool.node,McpPool.Service,wrapMcpPool),
  decorate(Form.node,Form.Service,wrapMcpForms),
];
