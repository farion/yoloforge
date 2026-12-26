// Pinned native streams and retry policy; no database, service or upstream call.
import assert from "node:assert/strict";
import test from "node:test";
import { mkdtemp, writeFile, readFile, symlink, rm } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

const modules = process.env.FACTORY_TEST_OPENCODE_MODULES;
const load = file => import(pathToFileURL(path.join(modules, file)));
async function fixture(run) {
  const directory = await mkdtemp(path.join(os.tmpdir(),"factory-model-startup-"));
  try {
    await writeFile(path.join(directory,"package.json"),'{"type":"module"}');
    await symlink(modules,path.join(directory,"node_modules"));
    await writeFile(path.join(directory,"model-startup.js"),
      await readFile(new URL("../runtime/model-startup.js",import.meta.url)));
    const runtime = await import(pathToFileURL(path.join(directory,"model-startup.js")));
    const effect = await load("effect/dist/index.js");
    const ai = await load("@opencode/ai/dist/effect.js");
    await run({...runtime,...effect,...ai});
  } finally {await rm(directory,{recursive:true,force:true});}
}
const request = {model:{provider:"openai",id:"gpt-6.2-astra",route:{}}};
const metadata = {type:"response-metadata",id:"response"};

test("OpenAI stops emitting in the middle of tool arguments: fail the read and release the stream", {skip:!modules,timeout:5000}, async () => {
  await fixture(async ({Effect,Stream,wrapModelClient,isRetryable,AIError}) => {
    let cancelled = 0, calls = 0;
    const start = {type:"tool-input-start",id:"call_patch",name:"patch"};
    const delta = {type:"tool-input-delta",id:"call_patch",delta:"*** Begin Patch\n"};
    const seen = [];
    const client = wrapModelClient({stream:() => {
      calls++;
      return Stream.concat(Stream.make(metadata,start,delta),Stream.never).pipe(
        Stream.ensuring(Effect.sync(()=>cancelled++)));
    }},30,40);
    const result = await Effect.runPromise(Effect.flip(Stream.runDrain(
      client.stream(request,{webSocket:()=>undefined}).pipe(Stream.tap(event=>Effect.sync(()=>seen.push(event)))))
      .pipe(Effect.timeout(1000))));
    assert.ok(result instanceof AIError);
    assert.equal(result.reason.code,"Timeout");
    assert.equal(result.reason.operation,"read","Native SessionStep must handle a partially streamed response");
    assert.equal(result.reason.transport,"websocket");
    assert.equal(isRetryable(result),true);
    assert.deepEqual(seen,[metadata,start,delta],"No tool arguments or native events are changed");
    assert.equal(cancelled,1);
    assert.equal(calls,1,"The guard never retries or executes tools itself");
  });
});

test("the output idle budget resets on progress and never becomes a total response deadline", {skip:!modules,timeout:5000}, async () => {
  await fixture(async ({Effect,Stream,wrapModelClient}) => {
    const events = [
      {type:"reasoning-start",id:"r"},
      ...Array.from({length:8},(_,index)=>({type:"reasoning-delta",id:"r",delta:String(index)})),
      {type:"reasoning-end",id:"r"},
    ];
    const native = {stream:()=>Stream.fromIterable(events).pipe(
      Stream.mapEffect(event=>Effect.as(Effect.sleep(15),event)))};
    assert.deepEqual(await Effect.runPromise(Stream.runCollect(
      wrapModelClient(native,60,80).stream(request))),events);
    // Providers with long silent reasoning keep their native policy, even
    // after they have begun emitting output.
    const other = {model:{provider:"deepseek"}};
    const delayed = {stream:()=>Stream.concat(Stream.make(events[0]),
      Stream.fromEffect(Effect.as(Effect.sleep(80),events[1])))};
    assert.deepEqual(await Effect.runPromise(Stream.runCollect(
      wrapModelClient(delayed,20,20).stream(other))),events.slice(0,2));
  });
});

test("silent OpenAI streams fail with a native retryable timeout and release the request", {skip:!modules,timeout:5000}, async () => {
  await fixture(async ({Effect,Stream,Option,wrapModelClient,isRetryable,AIError}) => {
    let cancelled = 0, calls = 0;
    const native = {stream:(input,options) => {
      assert.strictEqual(input,request);
      assert.equal(options.marker,"unchanged");
      calls++;
      return Stream.concat(Stream.make(metadata),Stream.never).pipe(
        Stream.ensuring(Effect.sync(()=>cancelled++)));
    }};
    // The historical path remains silent until somebody interrupts it.
    assert.ok(Option.isNone(await Effect.runPromise(Stream.runDrain(native.stream(request,{marker:"unchanged"}))
      .pipe(Effect.timeoutOption(30)))));
    assert.equal(cancelled,1);
    const result = await Effect.runPromise(Effect.flip(Stream.runDrain(
      wrapModelClient(native,30).stream(request,{marker:"unchanged"}))));
    assert.ok(result instanceof AIError);
    assert.equal(result.reason._tag,"Transport");
    assert.equal(result.reason.code,"Timeout");
    assert.equal(isRetryable(result),true);
    assert.equal(cancelled,2);
    assert.equal(calls,2,"The guard itself never replays requests");
  });
});

test("metadata cannot extend startup; output disables only the startup deadline without changing native events", {skip:!modules,timeout:5000}, async () => {
  await fixture(async ({Effect,Stream,wrapModelClient}) => {
    const heartbeat = Stream.fromEffectRepeat(Effect.as(Effect.sleep(5),metadata));
    const error = await Effect.runPromise(Effect.flip(Stream.runDrain(
      wrapModelClient({stream:()=>heartbeat},30).stream(request))));
    assert.equal(error.reason.code,"Timeout","Even regular metadata is not model output");
    for (const type of ["text-start","reasoning-start","tool-input-start","tool-input-error","tool-call"]) {
      const output = {type,id:"first",name:"execute_blender_code",input:{code:"test"}};
      const tail = {type:"text-end",id:"first"};
      const events = Stream.concat(Stream.make(metadata,output),
        Stream.fromEffect(Effect.as(Effect.sleep(60),tail)));
      const received = await Effect.runPromise(Stream.runCollect(
        wrapModelClient({stream:()=>events},30).stream(request)));
      assert.deepEqual(received,[metadata,output,tail]);
      assert.strictEqual(received[1],output,"No native content or tool arguments are rewritten");
    }
    const other = {model:{provider:"deepseek"}};
    const native = {stream:()=>Stream.fromEffect(Effect.as(Effect.sleep(60),metadata))};
    const original = native.stream;
    assert.deepEqual(await Effect.runPromise(Stream.runCollect(wrapModelClient(native,30).stream(other))),[metadata]);
    assert.strictEqual(native.stream,original);
  });
});

test("native steps recover partial tool streams, preserve completed tools and bound repeated read timeouts", {skip:!modules,timeout:5000}, async () => {
  await fixture(async ({Effect,Stream,LLMClient,wrapModelClient}) => {
    const {SessionStep} = await load("@opencode/core/dist/session/runner/step.js");
    const {SessionRunnerRetry} = await load("@opencode/core/dist/session/runner/retry.js");
    const {Bus} = await load("@opencode/core/dist/bus.js");
    const {Snapshot} = await load("@opencode/core/dist/snapshot.js");
    const {ToolOutput} = await load("@opencode/core/dist/tool-output.js");
    for (const scenario of ["recover","exhaust","long-tool","cancel"]) {
      let calls = 0, cancelled = 0;
      const tools = [], events = [], outcomes = [];
      const completed = {type:"tool-call",id:"call_done",name:"patch",input:{patchText:"already applied"}};
      const unfinished = {type:"tool-input-start",id:"call_partial",name:"patch"};
      const finish = {type:"step-finish",reason:{normalized:"stop",raw:"stop"},
        usage:{inputTokens:1,outputTokens:1,totalTokens:2}};
      const client = wrapModelClient({stream:()=> {
        calls++;
        const partial = scenario === "exhaust" || scenario === "cancel" || scenario === "recover" && calls === 1;
        // A retry gets the already recorded tool result in the native loop;
        // only the first provider response contains this completed call.
        const head = calls === 1 && scenario !== "cancel" ? [completed] : [];
        return (partial ? Stream.concat(Stream.make(...head,unfinished),Stream.never) :
          Stream.make(...head,finish)).pipe(Stream.ensuring(Effect.sync(()=>cancelled++)));
      }},200,40);
      const program = Effect.gen(function* () {
        const step = yield* SessionStep.make;
        const decide = yield* SessionRunnerRetry.policy("ses_test");
        const attempt = () => step.attempt({
          sessionID:"ses_test",assistantMessageID:`msg_${calls}`,agent:"build",
          model:{ref:{providerID:"factory-openai-test",id:"gpt-6.2-astra"},model:request.model,cost:[]},
          prepared:{request,options:{webSocket:()=>undefined},executeTool:input=>Effect.gen(function* () {
            tools.push(input.call.id);
            yield* Effect.sleep(100);
            return {output:{ok:true},content:[{type:"text",text:"ok"}]};
          })},
          recoverOverflow:Effect.succeed(false),isLocationClosed:()=>false,
          retry:(cause,error,retry)=>decide({cause,error,retry,agent:"build",
            model:{providerID:"factory-openai-test",id:"gpt-6.2-astra"},hook:()=>Effect.void}),
        });
        if (scenario === "cancel") return yield* attempt().pipe(Effect.timeoutOption(10));
        let retries = 0;
        while (true) {
          const result = yield* Effect.result(attempt());
          if (result._tag === "Failure") return {failed:true,retries};
          outcomes.push(result.success);
          if (result.success._tag !== "Retry") return {failed:false,retries};
          assert.equal(result.success.freshAssistant,true,"Partial output must get a fresh native assistant step");
          retries++;
          assert.ok(retries<=3);
        }
      }).pipe(
        Effect.provideService(LLMClient.Service,client),
        Effect.provideService(Bus.Service,{publish:(definition,data)=>Effect.sync(()=>events.push({type:definition.type,data}))}),
        Effect.provideService(Snapshot.Service,{capture:()=>Effect.succeed(undefined)}),
        Effect.provideService(ToolOutput.Service,{truncate:value=>Effect.succeed(value)}),
        Effect.scoped,
      );
      const result = await Effect.runPromise(program.pipe(Effect.timeout(3000)));
      if (scenario === "recover") assert.deepEqual(result,{failed:false,retries:1});
      if (scenario === "exhaust") assert.deepEqual(result,{failed:true,retries:3});
      if (scenario === "long-tool") assert.deepEqual(result,{failed:false,retries:0});
      if (scenario === "cancel") {
        assert.equal(calls,1);
        assert.deepEqual(tools,[]);
      } else {
        assert.deepEqual(tools,["call_done"],"A completed side effect executes exactly once; partial calls never execute");
      }
      if (scenario === "recover" || scenario === "exhaust") {
        assert.ok(events.some(event=>event.type==="session.step.failed"));
        assert.ok(outcomes.length>0);
      }
      assert.equal(cancelled,calls,"All transports are closed, including failed and cancelled ones");
    }
  });
});

test("startup budgets are per request; native failures, completion and cancellation are preserved", {skip:!modules,timeout:5000}, async () => {
  await fixture(async ({Effect,Stream,Option,wrapModelClient}) => {
    const nativeError = new Error("authorization denied");
    const failure = wrapModelClient({stream:()=>Stream.fail(nativeError)},30);
    assert.strictEqual(await Effect.runPromise(Effect.flip(Stream.runDrain(failure.stream(request)))),nativeError);
    assert.deepEqual(await Effect.runPromise(Stream.runCollect(
      wrapModelClient({stream:()=>Stream.empty},30).stream(request))),[]);
    let active = 0;
    const original = {
      compact:()=>undefined,generate:()=>undefined,
      stream:input=>Stream.unwrap(Effect.sync(()=>{
        active++;
        return input.started ? Stream.concat(Stream.make({type:"reasoning-start",id:"r"}),
          Stream.fromEffect(Effect.as(Effect.sleep(60),metadata))) : Stream.never;
      })).pipe(Stream.ensuring(Effect.sync(()=>active--))),
    };
    const client = wrapModelClient(original,30);
    assert.strictEqual(client.compact,original.compact);
    assert.strictEqual(client.generate,original.generate);
    const result = await Effect.runPromise(Effect.all([
      Effect.flip(Stream.runDrain(client.stream(request,{webSocket:()=>undefined}))),
      Stream.runCollect(client.stream({...request,started:true})),
    ],{concurrency:"unbounded"}));
    assert.equal(result[0].reason.transport,"websocket");
    assert.equal(result[0].reason.code,"Timeout");
    assert.equal(result[1].length,2,"Another request's output must not disable the silent request's deadline");
    const cancelled = await Effect.runPromise(Stream.runDrain(client.stream(request)).pipe(Effect.timeoutOption(10)));
    assert.ok(Option.isNone(cancelled));
    assert.equal(active,0,"Cancellation releases the native request");
  });
});

test("native session steps retry startup without replaying tools, and exhaust the native retry budget", {skip:!modules,timeout:5000}, async () => {
  await fixture(async ({Effect,Stream,LLMClient,wrapModelClient}) => {
    const {SessionStep} = await load("@opencode/core/dist/session/runner/step.js");
    const {SessionRunnerRetry} = await load("@opencode/core/dist/session/runner/retry.js");
    const {Bus} = await load("@opencode/core/dist/bus.js");
    const {Snapshot} = await load("@opencode/core/dist/snapshot.js");
    const {ToolOutput} = await load("@opencode/core/dist/tool-output.js");
    for (const scenario of ["recover","exhaust","long-tool","cancel"]) {
      let calls = 0, tools = 0, cancelled = 0;
      const events = [];
      const call = {type:"tool-call",id:"call_blender",name:"execute_blender_code",input:{code:"test"}};
      const bus = {publish:(definition,data)=>Effect.sync(()=>events.push({type:definition.type,data}))};
      const client = wrapModelClient({stream:()=> {
        calls++;
        const silent = scenario === "exhaust" || scenario === "cancel" || scenario === "recover" && calls === 1;
        const stream = silent ? Stream.concat(Stream.make(metadata),Stream.never) :
          Stream.concat(Stream.make(call),Stream.fromEffect(Effect.as(Effect.sleep(60),{type:"step-finish",
            reason:{normalized:"tool-calls",raw:"tool_calls"},usage:{inputTokens:1,outputTokens:1,totalTokens:2}})));
        return stream.pipe(Stream.ensuring(Effect.sync(()=>cancelled++)));
      }},30);
      const program = Effect.gen(function* () {
        const step = yield* SessionStep.make;
        const decide = yield* SessionRunnerRetry.policy("ses_test");
        const attempt = () => step.attempt({
          sessionID:"ses_test",assistantMessageID:"msg_same",agent:"build",
          model:{ref:{providerID:"factory-openai-test",id:"gpt-6.2-astra"},model:request.model,cost:[]},
          prepared:{request,options:{},executeTool:()=>Effect.gen(function* () {
            tools++;
            yield* Effect.sleep(90);
            return {output:{ok:true},content:[{type:"text",text:"ok"}]};
          })},
          recoverOverflow:Effect.succeed(false),isLocationClosed:()=>false,
          retry:(cause,error,retry)=>decide({cause,error,retry,agent:"build",
            model:{providerID:"factory-openai-test",id:"gpt-6.2-astra"},hook:()=>Effect.void}),
        });
        if (scenario === "cancel") {
          // A user interruption must stay an interruption, never a transport
          // timeout that triggers the automatic retry path.
          return yield* attempt().pipe(Effect.timeoutOption(10));
        }
        let retries = 0;
        while (true) {
          const result = yield* Effect.result(attempt());
          if (result._tag === "Failure") return {failed:true,retries};
          if (result.success._tag !== "Retry") return {failed:false,retries};
          retries++;
          assert.ok(retries<=3,"Native retry policy is finite");
        }
      }).pipe(
        Effect.provideService(LLMClient.Service,client),
        Effect.provideService(Bus.Service,bus),
        Effect.provideService(Snapshot.Service,{capture:()=>Effect.succeed(undefined)}),
        Effect.provideService(ToolOutput.Service,{truncate:value=>Effect.succeed(value)}),
        Effect.scoped,
      );
      const result = await Effect.runPromise(program.pipe(Effect.timeout(3000)));
      if (scenario === "recover") {
        assert.deepEqual(result,{failed:false,retries:1});
        assert.equal(calls,2);
        assert.equal(tools,1);
      } else if (scenario === "exhaust") {
        assert.deepEqual(result,{failed:true,retries:3});
        assert.equal(calls,4);
        assert.equal(tools,0);
        assert.ok(events.some(e=>e.type==="session.step.failed"));
      } else if (scenario === "long-tool") {
        assert.deepEqual(result,{failed:false,retries:0});
        assert.equal(calls,1);
        assert.equal(tools,1);
      } else {
        assert.equal(calls,1);
        assert.equal(tools,0);
      }
      assert.equal(cancelled,calls,"All cancelled/finished transports are released");
    }
  });
});
