import {Context, Effect, Layer} from "effect";
import {SessionRestart} from "@opencode/core/session/execution/restart";
import {SessionStore} from "@opencode/core/session/store";
import {SessionExecution} from "@opencode/core/session/execution";
import {Database} from "@opencode/core/database/database";
import {orderQuery, orderPositions, archivePage} from "./conversation-order.js";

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
export function conversationOrderOverride(options, database = Database) {
  // createRoutes configures this same provider before applying overrides.
  // Decorating Database.node would replace that configured provider with the
  // SDK's :memory: default and lose sessions AND credentials on every restart.
  return database.node.replace(database.configured(options).mapLayer(decorateOrderDatabase));
}

// createRoutes exposes its root services, not their private dependencies.
// Capture the SAME store/execution instances through SessionRestart's native
// dependency graph; never build a second execution owner for observations.
const observations = Layer.effect(FactoryContinuity, Effect.gen(function* () {
    const store = yield* SessionStore.Service;
    const execution = yield* SessionExecution.Service;
    return {
      pending: store.listSuspended(),
      order: (session, ids) => orderDb.all(orderQuery(session, ids)).pipe(Effect.map(orderPositions)),
      archive: input => Effect.gen(function* () {
        // Decode through the native store, retaining all original message data.
        // Keys come from the same immutable session_message.seq used to page it.
        if (!(yield* store.get(input.sessionID))) return undefined;
        if (input.cursor) {
          const anchor = yield* orderDb.all(orderQuery(input.sessionID, [input.cursor.id]));
          if (anchor.length !== 1) return yield* Effect.die("Archive source cursor no longer exists");
        }
        const messages = yield* store.messages(input);
        const ids = messages.slice(0, 16).map(message => message.id);
        const positions = orderPositions(yield* orderDb.all(orderQuery(input.sessionID, ids)));
        return archivePage(input, messages, positions);
      }),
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
