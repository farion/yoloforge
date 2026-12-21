// Keep native publication separate from optional observation. In particular,
// ephemeral permission/form events must never be batched with durable facts.
// gen is Effect.gen in the host; the dispatch contract has no platform services.
export function observePublication(native, record, gen) {
  return {
    ...native,
    publish:(definition, data, options) => gen(function* () {
      const result = yield* native.publish(definition, data, options);
      yield* record(definition, data, options);
      return result;
    }),
    publishAll:events => gen(function* () {
      const result = yield* native.publishAll(events);
      for (const args of events) yield* record(...args);
      return result;
    }),
  };
}
