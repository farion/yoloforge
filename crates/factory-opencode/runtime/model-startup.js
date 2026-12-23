// A connected transport (or response metadata) is not model output. In
// particular, HTTP/SSE keepalives must not leave a silent turn running forever.
import { AIError, LLMClient, TransportError } from "@opencode/ai/effect";
import { LayerNodePlatform } from "@opencode/core/effect/app-node-platform";
import { Deferred, Effect, Layer, Stream } from "effect";

export const OPENAI_STARTUP_TIMEOUT_MS = 90_000;
const outputEvents = new Set(["text-start","reasoning-start","tool-input-start",
  "tool-input-error","tool-call"]);

export const wrapModelClient = (native, timeout = OPENAI_STARTUP_TIMEOUT_MS) => ({
  ...native,
  stream: (request, ...options) => {
    const stream = native.stream(request, ...options);
    // Other providers explicitly support minutes of silent reasoning. Keep
    // their native timeout policies; this is the OpenAI startup boundary.
    if (request.model.provider !== "openai") return stream;
    return Stream.unwrap(Effect.gen(function* () {
      const output = yield* Deferred.make();
      const deadline = Deferred.await(output).pipe(
        Effect.timeoutOrElse({
          duration: timeout,
          orElse: () => Effect.fail(new AIError({reason:new TransportError({
            transport:options[0]?.webSocket ? "websocket" : "http",operation:"request",code:"Timeout",
            message:`OpenAI returned no model output within ${timeout} ms`,
          })})),
        }),
        // Once output starts there is no startup timer, including while a
        // tool runs. Native per-chunk limits continue to apply independently.
        Effect.andThen(Effect.never),
      );
      return stream.pipe(
        Stream.tap(event => outputEvents.has(event.type) ? Deferred.succeed(output, undefined) : Effect.void),
        Stream.interruptWhen(deadline),
      );
    }));
  },
});

// Keep native request cancellation and SessionRunner's bounded retry policy.
// Never interrupt/re-submit a user prompt or retry a tool in the host adapter.
export const modelStartupOverride = LayerNodePlatform.llmClient.replace(
  LayerNodePlatform.llmClient.mapLayer(layer => Layer.effect(LLMClient.Service,
    Effect.map(LLMClient.Service, native => wrapModelClient(native))).pipe(Layer.provide(layer))),
);
