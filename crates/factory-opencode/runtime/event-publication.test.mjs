import assert from "node:assert/strict";
import test from "node:test";
import {observePublication} from "./event-publication.js";

// Execute just the service-free generator dispatch. The separate pinned-native
// tests exercise Effect scheduling, actual Form/Permission services and tools.
const gen = body => body();
const run = iterator => {
  const result = iterator.next();
  assert.equal(result.done, true, "Dispatch must delegate effects, not acquire additional services");
  return result.value;
};
const fixture = () => {
  const calls = [], records = [];
  let failure;
  const native = {
    project:"native project function",
    publish:function* (...args) {
      if (failure) throw failure;
      calls.push(["publish", ...args]);
      return args;
    },
    publishAll:function* (events) {
      // Reproduce the pinned native bus's durable-only aggregate contract.
      const ids = events.map(([definition, data]) => data[definition.durable.aggregate]);
      assert.ok(ids.every(id => typeof id === "string" && id === ids[0]));
      if (failure) throw failure;
      calls.push(["publishAll", events]);
      return events;
    },
  };
  const bus = observePublication(native, function* (...args) {records.push(args);}, gen);
  return {native, bus, calls, records, fail:error => {failure=error;}};
};

test("question and handoff ephemeral events use native publish without a durable batch", () => {
  const f = fixture();
  for (const type of ["form.created", "form.replied", "form.cancelled", "permission.asked", "permission.replied"]) {
    const definition = {type};
    const data = {sessionID:"ses_factory", id:"interaction"};
    const options = {id:`native:${type}`, metadata:{source:"original"}, global:true};
    assert.throws(() => run(f.native.publishAll([[definition, data, options]])), TypeError,
      "The historical integration would crash before the native interaction became visible");
    const result = run(f.bus.publish(definition, data, options));
    [definition, data, options].forEach((value, index) => {
      assert.strictEqual(result[index], value);
      assert.strictEqual(f.calls.at(-1)[index+1], value);
      assert.strictEqual(f.records.at(-1)[index], value);
    });
  }
  assert.equal(f.calls.length, 5);
  assert.ok(f.calls.every(([method]) => method === "publish"));
  assert.equal(f.bus.project, f.native.project);
});

test("durable batch identity, options and native validation remain unchanged", () => {
  const f = fixture();
  const definition = {type:"session.revert.staged", durable:{aggregate:"sessionID", version:1}};
  const batch = [[definition, {sessionID:"ses_factory"}, {commit:"native callback"}],
    [definition, {sessionID:"ses_factory"}, {id:"native event"}]];
  assert.strictEqual(run(f.bus.publishAll(batch)), batch);
  assert.strictEqual(f.calls[0][1], batch);
  batch.forEach((args, index) => args.forEach((value, field) => assert.strictEqual(f.records[index][field], value)));
  assert.throws(() => run(f.bus.publishAll([[{type:"form.created"}, {sessionID:"ses_factory"}]])), TypeError);
  assert.throws(() => run(f.bus.publishAll([batch[0], [definition, {sessionID:"ses_other"}]])));
  assert.equal(f.records.length, 2, "Invalid native publications cannot create statistics or tool acknowledgements");
});

test("native publication failures never become successful questions or handoff receipts", () => {
  const f = fixture();
  const failure = new Error("native permission denied");
  f.fail(failure);
  assert.throws(() => run(f.bus.publish({type:"permission.asked"}, {sessionID:"ses_factory"})),
    error => error === failure);
  assert.throws(() => run(f.bus.publishAll([
    [{type:"durable", durable:{aggregate:"sessionID"}}, {sessionID:"ses_factory"}],
  ])), error => error === failure);
  assert.deepEqual(f.calls, []);
  assert.deepEqual(f.records, []);
});
