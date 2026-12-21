import {Context, Effect, Layer} from "effect";
import {SessionRestart} from "@opencode/core/session/execution/restart";
import {SessionStore} from "@opencode/core/session/store";
import {SessionExecution} from "@opencode/core/session/execution";

export class FactoryContinuity extends Context.Service()("yoloforge/FactoryContinuity") {}

// createRoutes exposes its root services, not their private dependencies.
// Capture the SAME store/execution instances through SessionRestart's native
// dependency graph; never build a second execution owner for observations.
const observations = Layer.effect(FactoryContinuity, Effect.gen(function* () {
    const store = yield* SessionStore.Service;
    const execution = yield* SessionExecution.Service;
    return {
      pending: store.listSuspended(),
      read: session => Effect.gen(function* () {
        const claimed = (yield* store.listSuspended()).includes(session);
        const active = yield* execution.isActive(session);
        return {claimed, active};
      }),
    };
  }));

export const continuityOverride = SessionRestart.node.replace(
  SessionRestart.node.mapLayer(native => Layer.merge(native, observations)),
);
