import {Context, Effect, Layer} from "effect";
import {SessionRestart} from "@opencode/core/session/execution/restart";
import {SessionStore} from "@opencode/core/session/store";
import {SessionExecution} from "@opencode/core/session/execution";
import {Database} from "@opencode/core/database/database";
import {orderQuery, orderPositions} from "./conversation-order.js";

export class FactoryContinuity extends Context.Service()("yoloforge/FactoryContinuity") {}
let orderDb;
// Capture the existing native database through its own node. It is a private
// transitive dependency of SessionStore, not an input of SessionRestart.
export const decorateOrderDatabase = native =>
  Layer.effect(Database.Service, Effect.gen(function* () {
    const database = yield* Database.Service;
    orderDb = database.db;
    return database;
  })).pipe(Layer.provide(native));
export const conversationOrderOverride = Database.node.replace(Database.node.mapLayer(decorateOrderDatabase));

// createRoutes exposes its root services, not their private dependencies.
// Capture the SAME store/execution instances through SessionRestart's native
// dependency graph; never build a second execution owner for observations.
const observations = Layer.effect(FactoryContinuity, Effect.gen(function* () {
    const store = yield* SessionStore.Service;
    const execution = yield* SessionExecution.Service;
    return {
      pending: store.listSuspended(),
      order: (session, ids) => orderDb.all(orderQuery(session, ids)).pipe(Effect.map(orderPositions)),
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
