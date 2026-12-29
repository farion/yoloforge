import { Context, Effect, Layer, Option, Schema, Stream, Scope } from "effect";
import { Tool } from "@opencode/core/tool";
import { Session } from "@opencode/core/session";
import { Snapshot } from "@opencode/core/snapshot";
import { Bus } from "@opencode/core/bus";
import { Ripgrep } from "@opencode/core/ripgrep";
import { Environment } from "@opencode/core/environment/index";
import { FileCapture, scanFiles, changedFiles } from "./statistics-capture.js";

class RestoreMeasurement extends Context.Service("yoloforge/RestoreMeasurement") {}
const capture = new FileCapture();
let sessions;
let statisticsBus;
let initializeStatistics;
let projectSearch;
let localEnvironment;
const owners = new Map();
const FileState = Schema.Struct({hash:Schema.String,binary:Schema.Boolean,
  dictionary:Schema.Array(Schema.String),order:Schema.Array(Schema.Number)});
const Fact = Bus.durable({
  type:"rpc.yoloforge.statistics",durable:{version:1,aggregate:"sessionID"},
  schema:{sessionID:Schema.String,kind:Schema.String,id:Schema.optional(Schema.String),message_id:Schema.optional(Schema.String),
    files:Schema.Array(Schema.Struct({path:Schema.String,before:Schema.optional(Schema.String),after:Schema.optional(Schema.String),
      states:Schema.optional(Schema.Array(FileState)),
      before_exists:Schema.Boolean,after_exists:Schema.Boolean,complete:Schema.optional(Schema.Boolean)})),
    missing:Schema.Boolean,order:Schema.optional(Schema.Number)},
});
const safe = promise => Effect.tryPromise(() => promise).pipe(
  Effect.catchCause(() => Effect.succeed(undefined)));

// Decorate the pinned implementations instead of rebuilding their dependency
// graphs or changing tool schemas, native history, permissions or results.
const decorate = (node, service, wrap, implementation = node) => node.replace(implementation.mapLayer(layer =>
  Layer.effect(service, Effect.gen(function*(){
    const native=yield* service;
    const scope=yield* Scope.Scope;
    return wrap(native,scope);
  })).pipe(Layer.provide(layer))));

export const wrapSession = native => {
    sessions = native;
    const measured = (id, operation) => Effect.uninterruptibleMask(restore => Effect.gen(function* () {
      const session = yield* native.get(id);
      const measurement = { root: session.location.directory, capture: undefined };
      const result = yield* Effect.exit(restore(operation.pipe(Effect.provideService(RestoreMeasurement, measurement))));
      if (measurement.capture && !measurement.published && statisticsBus) {
        yield* initializeStatistics.pipe(
          Effect.flatMap(() => statisticsBus.publish(Fact,{sessionID:id,kind:"session.revert.failed",...measurement.capture})),
          Effect.catchCause(() => Effect.void));
      }
      return yield* result;
    }));
    return { ...native, revert: {
      stage: input => measured(input.sessionID, native.revert.stage(input)),
      clear: id => measured(id, native.revert.clear(id)),
      commit: id => native.revert.commit(id),
    }};
  };
export const wrapSnapshot = native => ({ ...native,
    restore: input => Effect.gen(function* () {
      const current = yield* Effect.serviceOption(RestoreMeasurement);
      if (Option.isNone(current)) return yield* native.restore(input);
      const measurement = current.value;
      const paths = [...input.files.keys()];
      const before = yield* safe(scanFiles(measurement.root, undefined, paths));
      const result = yield* Effect.exit(native.restore(input));
      const after = yield* safe(scanFiles(measurement.root, undefined, paths));
      measurement.capture = before && after ? changedFiles(before, after) : { files: [], missing: true };
      return yield* result;
    }),
  });
const readOrControl = new Set(["read","grep","glob","list","search","webfetch","websearch",
  "question","task","subagent","spawn_agent","todoread","todowrite","skill"]);
// Factory RPCs and session metadata do not edit the checkout. Match exact
// names so an unrelated namespaced tool still gets measured.
const factoryControl = new Set([
  "factory_handoff","factory_turn_signal","factory_project_knowledge",
  "factory_list_values","factory_read_value","factory_publish_github_release",
  "factory_list_runners","factory_runner_logs","factory_project","factory_list_intents",
  "factory_list_sessions","factory_read_intent","factory_intent_history","factory_read_session",
  "factory_session_log","factory_project_log","factory_server_logs","factory_validation_runs",
  "factory_release_detail","factory_releases","factory_admin_context","factory_admin_manage","factory_models",
]);
const mutates = name => !factoryControl.has(name) && !readOrControl.has(name.split(".").at(-1));
export const wrapRipgrep = native => {projectSearch=native;return native;};
export const wrapEnvironment = native => {
  if (native.hostsServer) localEnvironment=native;
  return native;
};
const pathsFor = root => {
  return projectSearch && localEnvironment ? async () => {
    // FileSystem.find is a fuzzy-search index and deliberately refreshes
    // asynchronously. It cannot observe a file just created by this tool.
    // Use the native live enumerator, with the same ignore semantics.
    const entries = await Effect.runPromise(projectSearch.find({
      environment:localEnvironment,cwd:root,pattern:"*",hidden:true,follow:false,limit:100_001,
    }).pipe(Effect.timeout("3 seconds")));
    if (entries.length >= 100_001) throw new Error("Statistics file discovery exceeds limit");
    return entries.filter(entry=>entry.type==="file").map(entry => entry.path);
  } : undefined;
};
async function recordFiles(sessionID,id,files,messageID) {
  if (!statisticsBus) throw new Error("Statistics bus is starting");
  await Effect.runPromise(initializeStatistics);
  await Effect.runPromise(statisticsBus.publish(Fact,{sessionID,id,kind:"session.file.boundary",
    ...messageID ? {message_id:messageID} : {},...files}));
}
async function measurementOwner(id,session) {
  const visited=[];
  let current=id,info=session;
  while (!owners.has(current) && info.parentID) {
    if (visited.includes(current) || visited.length>=64) throw new Error("Invalid statistics session ancestry");
    visited.push(current);current=info.parentID;
    info=await Effect.runPromise(sessions.get(current));
  }
  const owner=owners.get(current) ?? current;
  for (const child of [...visited,id]) owners.set(child,owner);
  while (owners.size>4096) owners.delete(owners.keys().next().value);
  return owner;
}
const measure = (context,effect) => Effect.uninterruptibleMask(restore => Effect.gen(function* () {
  const session = sessions && (yield* safe(Effect.runPromise(sessions.get(context.sessionID))));
  // `tool.check` can run without a Session. It must not create one for stats.
  if (!session) return yield* restore(effect);
  const paths = pathsFor(session.location.directory);
  const emit = files => recordFiles(context.sessionID,context.id,files,context.messageID);
  // Parent and subagents belong to one measurement scope. Distinct Chats in
  // one checkout must not be conflated, but parallel children must not be
  // mistaken for unrelated Chats either.
  const owner=yield* safe(measurementOwner(context.sessionID,session));
  const finish = owner && (yield* safe(capture.begin(session.location.directory,paths,owner,emit)));
  const result = yield* Effect.exit(restore(effect));
  const files = finish && (yield* safe(finish()));
  if (!files) yield* safe(emit({files:[],missing:true}));
  return yield* result;
}));
export const wrapTool = (native,scope) => {
  let registered=false;
  let registration;
  const initialize=Effect.suspend(()=>registered || !native.transform ? Effect.void :
    Effect.promise(()=>registration ??= Promise.resolve().then(()=>Effect.runPromise(native.transform(editor=>{
      for (const tool of editor.list()) {
        if (!mutates(tool.name ?? tool.id) || tool.options?.permission==="read") continue;
        editor.update(tool.id,draft=>{
          const execute=draft.execute;
          draft.execute=(input,context)=>measure(context,execute(input,context));
        });
      }
    }).pipe(effect=>scope ? Effect.provideService(effect,Scope.Scope,scope) : effect))))
      .pipe(Effect.tap(()=>Effect.sync(()=>{registered=true;}))));
  return {...native,
    snapshot:(...args)=>Effect.flatMap(initialize,()=>Effect.map(native.snapshot(...args),snapshot=>({
      ...snapshot,
      execute:input=>{
        const original=snapshot.execute(input);
        // Registry executors cover direct AND nested Code Mode calls. Only
        // the built-in Code Mode executor itself is outside that registry.
        const measured=(input.call.name==="execute" || !native.transform && mutates(input.call.name)) ?
          measure({sessionID:input.sessionID,id:input.call.id,messageID:input.messageID},original) : original;
        return measured;
      },
    }))),
    ...native.check ? {check:input=>Effect.flatMap(initialize,()=>native.check(input))} : {},
    ...native.codeModeTools ? {codeModeTools:(...args)=>Effect.flatMap(initialize,()=>native.codeModeTools(...args))} : {},
  };
};
export const wrapBus = native => {
    statisticsBus = native;
    let registered = false;
    let registration;
    const initialize = Effect.suspend(() => registered ? Effect.void :
      Effect.promise(()=>registration ??= Promise.resolve().then(()=>Effect.runPromise(native.project(Fact, () => Effect.void))))
        .pipe(Effect.tap(() => Effect.sync(() => {registered = true;}))));
    initializeStatistics = initialize;
    const prepare = (definition, data) => Effect.gen(function* () {
      let files;
      let fact;
      let restore;
      if (["permission.asked","permission.replied","form.created","form.replied","form.cancelled"].includes(definition.type)) {
        const form = data.form ?? data;
        const sessionID = data.sessionID ?? form.sessionID;
        const id = definition.type.startsWith("permission.") ? data.requestID ?? data.id : form.id;
        if (sessionID && id) fact = {
          sessionID,id:`${definition.type.startsWith("permission.") ? "permission" : "form"}:${id}`,
          kind:["permission.asked","form.created"].includes(definition.type) ? "session.wait.started" : "session.wait.ended",
          files:[],missing:false,
        };
      }
      if (["session.revert.staged","session.revert.cleared"].includes(definition.type)) {
        const current = yield* Effect.serviceOption(RestoreMeasurement);
        if (Option.isSome(current)) {restore=current.value;files = restore.capture;}
      }
      return { files, fact, restore };
    });
    const acknowledge = prepared => {
      if (prepared.restore) prepared.restore.published=true;
    };
    const factFor = (definition,data,prepared) => prepared.fact ?? {
         sessionID:data.sessionID,kind:definition.type,...data.id ? {id:data.id} : {},...prepared.files,
      };
    const publishAll = events => Effect.gen(function* () {
      const prepared = yield* Effect.forEach(events,([definition,data])=>prepare(definition,data));
      if (!prepared.some(item=>item.files || item.fact)) return yield* native.publishAll(events);
      yield* initialize;
      const entries=[...events];
      for (const [index,item] of prepared.entries()) {
        if (item.files || item.fact) entries.push([Fact,factFor(events[index][0],events[index][1],item)]);
      }
      const result=yield* native.publishAll(entries);
      prepared.forEach(acknowledge);
      return result.slice(0,events.length);
    });
    return { ...native,
      publish: (definition, data, options) => Effect.gen(function* () {
        const prepared=yield* prepare(definition,data);
        if (!prepared.files && !prepared.fact) return yield* native.publish(definition,data,options);
        // Only durable events can share the statistics transaction. In
        // particular permission.asked/replied must retain native live delivery.
        if (definition.durable) {
          return (yield* publishAll([[definition,data,options]]))[0];
        }
        const result = yield* native.publish(definition,data,options);
        // Live delivery has already succeeded. Optional statistics must not
        // turn a native question or handoff into a failed tool invocation.
        acknowledge(prepared);
        yield* initialize.pipe(
          Effect.flatMap(() => native.publish(Fact,factFor(definition,data,prepared))),
          Effect.catchCause(() => Effect.void));
        return result;
      }),
      publishAll,
    };
  };

// Host-only, authenticated source endpoint. Native Session.log intentionally
// filters out plugin events, and top-level event metadata is volatile. Facts
// therefore have their own durable schema and are read from the same raw bus
// log, not injected into prompts, tool metadata or transcript messages.
export async function statisticsLog(sessionID, after) {
  if (!sessions || !statisticsBus) throw new Error("Native statistics services are starting");
  // The durable bus log is the source, not the current session projection.
  // Historical/deleted sessions can retain events; a missing projection must
  // not turn a valid log read into a permanent HTTP 503 retry loop.
  await Effect.runPromise(initializeStatistics);
  let readBytes = 0, byteBoundary = false;
  const raw = await Effect.runPromise(Stream.runCollect(statisticsBus.log({
    aggregateID:sessionID,after,follow:false,
  }).pipe(Stream.filter(item => !Bus.isSynced(item)),Stream.takeUntil(item => {
    readBytes += Buffer.byteLength(JSON.stringify(item),"utf8");
    byteBoundary = readBytes >= 3 * 1024 * 1024;
    return byteBoundary;
  }),Stream.take(64))));
  const events = [];
  let sequence = after, size = 0, fileCount = 0, truncated = false;
  for (const event of raw) {
    if (event.type === Fact.type || event.type.startsWith("session.execution.")) {
      const value = event.type === Fact.type ? {...event,type:event.data.kind,
        metadata:{factory_statistics:event.data}} : event;
      // Do not duplicate file contents in both the raw data and the transport
      // metadata. data retains only the original session/tool identity.
      if (event.type === Fact.type) value.data = {sessionID:event.data.sessionID,id:event.data.id};
      const bytes = Buffer.byteLength(JSON.stringify(value),"utf8");
      const count = event.type === Fact.type ? event.data.files.length : 0;
      if ((size + bytes > 3 * 1024 * 1024 || fileCount + count > 256) && events.length) {truncated = true;break;}
      size += bytes;fileCount += count;events.push(value);
    }
    sequence = Math.max(sequence,event.durable?.seq ?? sequence);
  }
  const active = sessions.active ? (await Effect.runPromise(sessions.active)).has(sessionID) : false;
  return {events,after:sequence,more:truncated || byteBoundary || raw.length === 64,sampled_at:Date.now(),active};
}
export const statisticsOverrides = [
  decorate(Environment.node, Environment.Service, wrapEnvironment),
  decorate(Ripgrep.node, Ripgrep.Service, wrapRipgrep),
  decorate(Session.node, Session.Service, wrapSession),
  decorate(Snapshot.node, Snapshot.Service, wrapSnapshot),
  decorate(Tool.node, Tool.Service, wrapTool),
  // The SDK's default bus retains operational projections but not its event
  // log. Statistics must be replayable after process/Runner restarts.
  decorate(Bus.node, Bus.Service, wrapBus, Bus.configured({persist:true})),
];
