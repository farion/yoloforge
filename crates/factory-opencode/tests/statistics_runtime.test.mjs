// Real pinned Effect/native module contracts, fake services. No database or
// Factory/OpenCode service is started.
import assert from "node:assert/strict";
import test from "node:test";
import { mkdtemp, writeFile, readFile, symlink, rm, readdir } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { execFile } from "node:child_process";
import { promisify } from "node:util";

const modules = process.env.FACTORY_TEST_OPENCODE_MODULES;
test("durable statistics remain readable after the native session projection is gone", {skip:!modules}, async()=>{
  const directory=await mkdtemp(path.join(os.tmpdir(),"factory-statistics-retained-"));
  try {
    await writeFile(path.join(directory,"package.json"),'{"type":"module"}');
    await symlink(modules,path.join(directory,"node_modules"),process.platform==="win32"?"junction":"dir");
    for (const file of ["statistics-runtime.js","statistics-capture.js"])
      await writeFile(path.join(directory,file),await readFile(new URL(`../runtime/${file}`,import.meta.url)));
    const {Effect,Stream}=await import(pathToFileURL(path.join(modules,"effect/dist/index.js")));
    const {wrapSession,wrapBus,statisticsLog}=await import(pathToFileURL(path.join(directory,"statistics-runtime.js")));
    let projections=0;
    wrapSession({get:()=>{projections++;return Effect.fail(new Error("Session not found"));},
      active:Effect.succeed(new Set()),revert:{}});
    wrapBus({project:()=>Effect.void,log:({aggregateID,after})=>{
      assert.equal(aggregateID,"ses_deleted");
      return Stream.fromIterable(after ? [] : [{
        type:"session.execution.started",created:10,durable:{seq:1},data:{sessionID:aggregateID},
      }]);
    }});
    const page=await statisticsLog("ses_deleted",0);
    assert.equal(page.events.length,1);
    assert.equal(page.after,1);
    assert.equal(page.more,false);
    const end=await statisticsLog("ses_deleted",1);
    assert.deepEqual(end.events,[]);
    assert.equal(end.after,1);
    assert.equal(projections,0,"The durable log must not depend on session existence");
    const backlog=[
      {type:"unrelated",created:10,durable:{seq:1},data:{sessionID:"ses_deleted",output:"界".repeat(1_100_000)}},
      {type:"session.execution.started",created:11,durable:{seq:2},data:{sessionID:"ses_deleted"}},
    ];
    wrapBus({project:()=>Effect.void,log:({after})=>Stream.fromIterable(backlog.filter(event=>event.durable.seq>after))});
    const bounded=await statisticsLog("ses_deleted",0);
    assert.deepEqual(bounded.events,[]);
    assert.equal(bounded.after,1);
    assert.equal(bounded.more,true,"A UTF-8 byte boundary must not be reported as a caught-up source");
    assert.equal((await statisticsLog("ses_deleted",bounded.after)).after,2);
  } finally {await rm(directory,{recursive:true,force:true});}
});
test("interaction statistics respect ephemeral publish and the durable-only batch contract", {skip:!modules}, async()=>{
  const directory=await mkdtemp(path.join(os.tmpdir(),"factory-statistics-bus-"));
  try {
    await writeFile(path.join(directory,"package.json"),'{"type":"module"}');
    await symlink(modules,path.join(directory,"node_modules"),process.platform==="win32"?"junction":"dir");
    for (const file of ["statistics-runtime.js","statistics-capture.js","event-publication.js"])
      await writeFile(path.join(directory,file),await readFile(new URL(`../runtime/${file}`,import.meta.url)));
    const {Effect,Schema}=await import(pathToFileURL(path.join(modules,"effect/dist/index.js")));
    const {Bus}=await import(pathToFileURL(path.join(modules,"@opencode/core/dist/bus.js")));
    const {Event:PermissionEvent}=await import(pathToFileURL(path.join(modules,"@opencode/core/dist/permission.js")));
    const {Event:FormEvent}=await import(pathToFileURL(path.join(modules,"@opencode/core/dist/form.js")));
    const definitions = [...PermissionEvent.Definitions, ...FormEvent.Definitions];
    const {wrapBus,wrapSession,wrapSnapshot}=await import(pathToFileURL(path.join(directory,"statistics-runtime.js")));
    const interactions=[
      ["form.created",{form:{sessionID:"ses_test",id:"form_answer"}}],
      ["form.replied",{sessionID:"ses_test",id:"form_answer",answers:[["yes"]]}],
      ["form.created",{form:{sessionID:"ses_test",id:"form_cancel"}}],
      ["form.cancelled",{sessionID:"ses_test",id:"form_cancel"}],
      ["permission.asked",{sessionID:"ses_test",id:"permission",permission:"factory_handoff",patterns:["*"]}],
      ["permission.replied",{sessionID:"ses_test",requestID:"permission",reply:"reject"}],
    ].map(([type,data])=>[definitions.find(definition=>definition.type===type),data,
      {id:`native:${type}`,metadata:{native:true},global:true}]);
    const durable=Bus.durable({type:"session.revert.staged",
      durable:{aggregate:"sessionID",version:1},schema:{sessionID:Schema.String}});
    const batch=[[durable,{sessionID:"ses_test"},{id:"batch:1"}],
      [durable,{sessionID:"ses_test"},{id:"batch:2"}]];
    for (const fault of [undefined,"registration","statistics","defect"]) {
      const calls=[],facts=[],batches=[],persisted=[];
      const nativeFailure={reason:"native permission failure"};
      let rejectNative=false;
      const storeFact=data=>{
        if (fault==="statistics") throw new Error("statistics storage failed");
        if (fault==="defect") throw new Error("statistics defect");
        facts.push(data);
      };
      const native={
        project:()=>fault==="registration" ? Effect.fail(new Error("statistics registration failed")) : Effect.void,
        publish:(...args)=>Effect.suspend(()=>{
          if (args[0].type==="rpc.yoloforge.statistics") {
            assert.ok(args[0].durable);
            storeFact(args[1]);
            return Effect.succeed({statistics:true});
          }
          calls.push(args);
          return rejectNative ? Effect.fail(nativeFailure) : Effect.succeed(args);
        }),
        publishAll:entries=>Effect.sync(()=>{
          // Like OpenCode 2.4.1: dereference durable.aggregate, and require
          // every entry to belong to the same aggregate before publishing.
          const aggregates=entries.map(([definition,data])=>data[definition.durable.aggregate]);
          assert.ok(aggregates.every(id=>typeof id==="string" && id===aggregates[0]));
          // Validate the entire transaction before committing any event.
          if (fault && entries.some(([definition])=>definition.type==="rpc.yoloforge.statistics"))
            throw new Error("statistics transaction failed");
          const ids=entries.map(([, ,options])=>options?.id).filter(Boolean);
          assert.equal(new Set(ids).size,ids.length);
          assert.ok(ids.every(id=>!persisted.includes(id)));
          batches.push(entries);
          persisted.push(...ids);
          for (const [definition,data] of entries)
            if (definition.type==="rpc.yoloforge.statistics") storeFact(data);
          return entries;
        }),
      };
      const bus=wrapBus(native);
      // Reproduce the historical shared failure before exercising the repair:
      // neither question (Form.Created) nor handoff (Permission.Asked) may be
      // sent through the durable-only batch API by the host integration.
      for (const type of ["form.created","permission.asked"]) {
        const event=interactions.find(([definition])=>definition.type===type);
        await assert.rejects(Effect.runPromise(native.publishAll([event])),
          /durable|aggregate/u);
      }
      for (const args of interactions) {
        assert.equal(args[0].durable,undefined);
        assert.strictEqual(await Effect.runPromise(bus.publish(...args)),calls.at(-1));
        args.forEach((value,index)=>assert.strictEqual(calls.at(-1)[index],value));
      }
      assert.equal(batches.length,0);
      if (!fault) {
        assert.deepEqual(facts.map(f=>[f.kind,f.id]),[
          ["session.wait.started","form:form_answer"],["session.wait.ended","form:form_answer"],
          ["session.wait.started","form:form_cancel"],["session.wait.ended","form:form_cancel"],
          ["session.wait.started","permission:permission"],["session.wait.ended","permission:permission"],
        ]);
        assert.ok(facts.every(f=>f.sessionID==="ses_test" && !f.missing && f.files.length===0));
      } else assert.equal(facts.length,0);
      const snapshot=wrapSnapshot({restore:()=>Effect.void});
      const session=wrapSession({
        get:()=>Effect.succeed({location:{directory}}),
        revert:{
          stage:()=>snapshot.restore({files:new Map()}).pipe(Effect.flatMap(()=>bus.publishAll(batch))),
          clear:()=>Effect.void,commit:()=>Effect.void,
        },
      });
      if (fault) await assert.rejects(Effect.runPromise(session.revert.stage({sessionID:"ses_test"})));
      else {
        assert.deepEqual(await Effect.runPromise(session.revert.stage({sessionID:"ses_test"})),batch);
        assert.deepEqual(batches[0].slice(0,2),batch);
        assert.equal(batches[0].length,4);
      }
      if (!fault) {
        assert.deepEqual(facts.slice(-2).map(f=>f.kind),["session.revert.staged","session.revert.staged"]);
        assert.ok(facts.slice(-2).every(f=>f.sessionID==="ses_test" && !f.missing));
        const before=facts.length;
        // Retrying already persisted native IDs must not append duplicate facts.
        await assert.rejects(Effect.runPromise(bus.publishAll(batch)));
        assert.equal(facts.length,before);
        const durablePermission=Bus.durable({type:"permission.asked",
          durable:{aggregate:"sessionID",version:1},schema:{sessionID:Schema.String,id:Schema.String}});
        const data={sessionID:"ses_test",id:"durable_handoff"};
        const options={id:"durable:handoff",metadata:{native:true}};
        const result=await Effect.runPromise(bus.publish(durablePermission,data,options));
        assert.strictEqual(result,batches.at(-1)[0]);
        assert.strictEqual(result[2],options);
        assert.equal(facts.length,before+1);
        assert.equal(facts.at(-1).id,"permission:durable_handoff");
      } else {
        assert.equal(batches.length,0);
        assert.equal(persisted.length,0);
        assert.equal(facts.length,0);
      }
      // The decorator must not "fix" invalid callers by making volatile events
      // durable or by splitting a native transaction into individual publishes.
      await assert.rejects(Effect.runPromise(bus.publishAll([interactions[0]])));
      const otherAggregate=[[durable,{sessionID:"ses_other"}],batch[0]];
      await assert.rejects(Effect.runPromise(bus.publishAll(otherAggregate)));
      rejectNative=true;
      const count=facts.length;
      assert.strictEqual(await Effect.runPromise(Effect.flip(bus.publish(...interactions[4]))),nativeFailure);
      assert.equal(facts.length,count);
    }
  } finally {await rm(directory,{recursive:true,force:true});}
});
test("statistics host overrides load the pinned server graph without starting services", {skip:!modules}, async()=>{
  const directory=await mkdtemp(path.join(os.tmpdir(),"factory-statistics-host-"));
  try {
    await writeFile(path.join(directory,"package.json"),'{"type":"module"}');
    await symlink(modules,path.join(directory,"node_modules"),process.platform==="win32"?"junction":"dir");
    for (const file of ["server.js","continuity.js","conversation-order.js","scope.js","plugin-runtime.js","statistics-runtime.js","statistics-capture.js","event-publication.js",
      "native-runtime.js","native-models.js","native-auth.js","native-scope.js","native-catalog.js","model-startup.js","mcp-elicitation.js"]) {
      await writeFile(path.join(directory,file),await readFile(new URL(`../runtime/${file}`,import.meta.url)));
    }
    const result=await promisify(execFile)(process.env.FACTORY_TEST_OPENCODE_BINARY ?? process.execPath,
      [path.join(directory,"server.js"),"--check"],{timeout:10_000,env:{...process.env,BUN_BE_BUN:"1"}});
    assert.ok(result.stdout.includes("Native OpenCode modules loaded; no server or database started."));
  } finally {await rm(directory,{recursive:true,force:true});}
});
test("native wrappers preserve tool results/errors and record shell and revert facts durably", {skip:!modules}, async () => {
  const directory = await mkdtemp(path.join(os.tmpdir(),"factory-statistics-native-"));
  try {
    await writeFile(path.join(directory,"package.json"),'{"type":"module"}');
    await symlink(modules,path.join(directory,"node_modules"),process.platform==="win32"?"junction":"dir");
    for (const file of ["statistics-runtime.js","statistics-capture.js","event-publication.js"])
      await writeFile(path.join(directory,file),await readFile(new URL(`../runtime/${file}`,import.meta.url)));
    const { Effect,Schema,Stream,Fiber,Scope,Exit } = await import(pathToFileURL(path.join(modules,"effect/dist/index.js")));
    const {wrapSession,wrapTool,wrapSnapshot,wrapBus,statisticsLog,wrapRipgrep,wrapEnvironment} =
      await import(pathToFileURL(path.join(directory,"statistics-runtime.js")));
    const {fileState}=await import(pathToFileURL(path.join(directory,"statistics-capture.js")));
    const state=text=>fileState(Buffer.from(text));
    const {mkdir} = await import("node:fs/promises");
    const checkout = path.join(directory,"checkout");
    await mkdir(checkout);
    wrapEnvironment({hostsServer:true});
    let enumerations=0;
    wrapRipgrep({find:input=>Effect.promise(async()=>{
      assert.equal(input.cwd,checkout);assert.equal(input.hidden,true);assert.equal(input.follow,false);
      enumerations++;
      return (await readdir(checkout)).map(path=>({path,type:"file"}));
    })});
    await writeFile(path.join(checkout,"a.rs"),"user\n");
    const published=[];
    let rejectNext=false;
    const publish=(definition,data,options) => Effect.sync(() => {
      if (rejectNext) {rejectNext=false;throw new Error("simulated commit failure");}
      // Exactly as the pinned bus: persist definition.data, not metadata.
      const persisted=definition.data ? Schema.decodeUnknownSync(definition.data)(
        JSON.parse(JSON.stringify(Schema.encodeUnknownSync(definition.data)(data)))) : data;
      const event={type:definition.type,data:persisted,created:published.length+1,
        ...definition.durable ? {durable:{seq:published.length+1}} : {}};
      published.push(event);
      return event;
    });
    const bus=wrapBus({publish,project:()=>Effect.void,
      publishAll:entries=>Effect.suspend(()=>{
        const aggregates=entries.map(([definition,data])=>data[definition.durable.aggregate]);
        assert.ok(aggregates.every(id=>typeof id==="string" && id===aggregates[0]));
        if (rejectNext) {rejectNext=false;return Effect.fail(new Error("simulated commit failure"));}
        return Effect.all(entries.map(args=>publish(...args)));
      }),
      log:({after})=>Stream.fromIterable(published.filter(e=>e.durable?.seq>after)),
    });
    const snapshot=wrapSnapshot({restore:() => Effect.promise(() => writeFile(path.join(checkout,"a.rs"),"user\n"))});
    const session=wrapSession({
      get:() => Effect.succeed({location:{directory:checkout}}),
      active:Effect.succeed(new Set(["ses_child"])),
      revert:{
        stage:() => snapshot.restore({files:new Map([["a.rs","existing-native-tree"]])}).pipe(
          Effect.flatMap(() => bus.publish({type:"session.revert.staged",durable:{aggregate:"sessionID",version:1}},
            {sessionID:"ses_child"}))),
        clear:()=>Effect.void,commit:()=>Effect.void,
      },
    });
    const result={content:"original shell result",metadata:{native:"unchanged"}};
    const tools=wrapTool({snapshot:() => Effect.succeed({
      execute:()=>Effect.promise(async()=>{
        // Opaque subprocess writes: no file path or patch tool metadata.
        await promisify(execFile)(process.execPath,["-e",
          "require('node:fs').writeFileSync(process.argv[1], 'user\\nshell\\n')",path.join(checkout,"a.rs")]);
        return result;
      }),
    })});
    const tool=await Effect.runPromise(tools.snapshot());
    assert.strictEqual(await Effect.runPromise(tool.execute({sessionID:"ses_child",call:{id:"call_shell",name:"shell"}})),result);
    await Effect.runPromise(bus.publish({type:"session.tool.success"},{sessionID:"ses_child",id:"call_shell"}));
    const facts=()=>published.filter(e=>e.type==="rpc.yoloforge.statistics").map(e=>e.data);
    const shell=facts()[0];
    assert.equal(shell.missing,false);
    assert.deepEqual(shell.files[0].states,[state("user\n"),state("user\nshell\n")]);
    await Effect.runPromise(session.revert.stage({sessionID:"ses_child",messageID:"msg_original"}));
    const revert=facts()[1];
    assert.deepEqual(revert.files[0].states[1],state("user\n"));
    const failure={_tag:"test_failure"};
    const failed=wrapTool({snapshot:()=>Effect.succeed({execute:()=>Effect.promise(async()=>{
      await writeFile(path.join(checkout,"a.rs"),"partial\n");
    }).pipe(Effect.flatMap(()=>Effect.fail(failure)))})});
    const failureTool=await Effect.runPromise(failed.snapshot());
    const exit=await Effect.runPromise(Effect.exit(failureTool.execute({sessionID:"ses_child",call:{id:"call_fail",name:"shell"}})));
    assert.equal(exit._tag,"Failure");
    await Effect.runPromise(bus.publish({type:"session.tool.failed"},{sessionID:"ses_child",id:"call_fail"}));
    assert.deepEqual(facts()[2].files[0].states[1],state("partial\n"));
    const replay=await statisticsLog("ses_child",0);
    assert.equal(replay.events.length,3);
    assert.deepEqual(replay.events[0].metadata.factory_statistics.files[0].states,shell.files[0].states);
    assert.equal(replay.after,published.filter(e=>e.durable).at(-1).durable.seq);
    assert.equal(replay.active,true);
    assert.ok(replay.sampled_at>0);
    await Effect.runPromise(bus.publish({type:"permission.asked"},{sessionID:"ses_child",id:"p"}));
    await Effect.runPromise(bus.publish({type:"form.created"},{form:{sessionID:"ses_child",id:"f"}}));
    await Effect.runPromise(bus.publish({type:"permission.replied"},{sessionID:"ses_child",requestID:"p"}));
    await Effect.runPromise(bus.publish({type:"form.cancelled"},{sessionID:"ses_child",id:"f"}));
    assert.deepEqual(facts().slice(-4).map(f=>[f.kind,f.id]),[
      ["session.wait.started","permission:p"],["session.wait.started","form:f"],
      ["session.wait.ended","permission:p"],["session.wait.ended","form:f"],
    ]);
    await Effect.runPromise(tool.execute({sessionID:"ses_child",call:{id:"call_retry",name:"shell"}}));
    const beforeRetry=facts().length;
    rejectNext=true;
    await assert.rejects(Effect.runPromise(bus.publish({type:"session.tool.success"},{sessionID:"ses_child",id:"call_retry"})));
    assert.equal(facts().length,beforeRetry);
    await Effect.runPromise(bus.publish({type:"session.tool.success"},{sessionID:"ses_child",id:"call_retry"}));
    assert.equal(facts().length,beforeRetry);
    let written;
    const wrote=new Promise(resolve=>written=resolve);
    const cancellable=wrapTool({snapshot:()=>Effect.succeed({
      execute:()=>Effect.promise(async()=>{
        await writeFile(path.join(checkout,"a.rs"),"cancelled partial\n");written();
      }).pipe(Effect.flatMap(()=>Effect.never)),
    })});
    const cancellationTool=await Effect.runPromise(cancellable.snapshot());
    const fiber=Effect.runFork(cancellationTool.execute({sessionID:"ses_child",call:{id:"cancel",name:"shell"}}));
    await wrote;
    await Effect.runPromise(Fiber.interrupt(fiber));
    await Effect.runPromise(bus.publish({type:"session.execution.interrupted"},{sessionID:"ses_child"}));
    assert.deepEqual(facts().at(-1).files[0].states[1],state("cancelled partial\n"));
    const partialSnapshot=wrapSnapshot({restore:()=>Effect.promise(async()=>{
      await writeFile(path.join(checkout,"a.rs"),"failed revert partial\n");
    }).pipe(Effect.flatMap(()=>Effect.fail(failure)))});
    const partialSession=wrapSession({get:()=>Effect.succeed({location:{directory:checkout}}),
      revert:{stage:()=>partialSnapshot.restore({files:new Map([["a.rs","native-tree"]])}),
        clear:()=>Effect.void,commit:()=>Effect.void}});
    const revertFailure=await Effect.runPromise(Effect.exit(partialSession.revert.stage({sessionID:"ses_child"})));
    assert.equal(revertFailure._tag,"Failure");
    assert.equal(facts().at(-1).kind,"session.revert.failed");
    assert.deepEqual(facts().at(-1).files[0].states[1],state("failed revert partial\n"));
    // Code Mode invokes registered executors directly, not Snapshot.execute
    // for every nested tool. The registry adapter must cover that path too.
    await writeFile(path.join(checkout,"a.rs"),"user\n");
    const registry=new Map([["shell",{id:"shell",execute:()=>Effect.promise(async()=>{
      await writeFile(path.join(checkout,"a.rs"),"user\n");
      return result;
    })}],["custom_update",{id:"custom_update",execute:()=>Effect.promise(async()=>{
      await writeFile(path.join(checkout,"a.rs"),"custom\n");return result;
    })}]]);
    const controls=["factory_handoff","factory_turn_signal","factory_runner_logs"];
    const controlCalls=[];
    for (const name of controls) registry.set(name,{id:name,execute:()=>Effect.sync(()=>{
      controlCalls.push(name);
      return result;
    })});
    const scope=await Effect.runPromise(Scope.make());
    let transforms=0;
    const nested=wrapTool({
      transform:callback=>Effect.gen(function*(){
        yield* Scope.Scope;
        transforms++;
        callback({list:()=>[...registry.values()],update:(id,edit)=>edit(registry.get(id))});
        return {dispose:Effect.void};
      }),
      snapshot:()=>Effect.succeed({
        execute:input=>input.call.name==="execute" ? Effect.gen(function*(){
          yield* Effect.promise(()=>writeFile(path.join(checkout,"a.rs"),"temporary\n"));
          yield* registry.get("shell").execute({}, {sessionID:"ses_child",id:"nested_shell"});
          yield* Effect.promise(()=>writeFile(path.join(checkout,"a.rs"),"final\n"));
          return result;
        }) : registry.get(input.call.name).execute({}, {sessionID:input.sessionID,id:input.call.id}),
      }),
    },scope);
    const [nestedSnapshot]=await Promise.all([Effect.runPromise(nested.snapshot()),Effect.runPromise(nested.snapshot())]);
    assert.equal(transforms,1);
    const beforeControls=enumerations;
    const legacyControls=await Effect.runPromise(wrapTool({snapshot:()=>Effect.succeed({
      execute:input=>registry.get(input.call.name).execute(),
    })}).snapshot());
    for (const executor of [nestedSnapshot,legacyControls]) {
      for (const name of controls) assert.strictEqual(await Effect.runPromise(executor.execute({
        sessionID:"ses_child",call:{id:name,name},
      })),result);
    }
    assert.deepEqual(controlCalls,[...controls,...controls]);
    assert.equal(enumerations,beforeControls,"Handoff and metadata must never wait for checkout scans");
    const beforeNested=facts().length;
    assert.strictEqual(await Effect.runPromise(nestedSnapshot.execute({
      sessionID:"ses_child",call:{id:"outer_execute",name:"execute"},
    })),result);
    const changes=facts().slice(beforeNested).flatMap(f=>f.files)
      .map(f=>f.states);
    assert.deepEqual(changes,[["user\n","temporary\n"],["temporary\n","user\n"],["user\n","final\n"]].map(pair=>pair.map(state)));
    const beforeDirect=facts().length;
    await Effect.runPromise(nestedSnapshot.execute({sessionID:"ses_child",call:{id:"direct_shell",name:"shell"}}));
    assert.equal(facts().length,beforeDirect+1);
    await Effect.runPromise(nestedSnapshot.execute({sessionID:"ses_child",call:{id:"custom",name:"custom_update"}}));
    assert.deepEqual(facts().at(-1).files[0].states[1],state("custom\n"));
    wrapSession({get:id=>Effect.succeed({location:{directory:checkout},...id==="ses_nested"?{parentID:"ses_child"}:{}}),
      active:Effect.succeed(new Set(["ses_child","ses_nested"])),
      revert:{stage:()=>Effect.void,clear:()=>Effect.void,commit:()=>Effect.void}});
    let arrivals=0,release;
    const entered=new Promise(resolve=>release=resolve);
    const parallel=wrapTool({snapshot:()=>Effect.succeed({execute:input=>Effect.promise(async()=>{
      arrivals++;if (arrivals===2) release();
      await entered;
      await writeFile(path.join(checkout,`${input.sessionID}.rs`),"parallel\n");
      return result;
    })})});
    const parallelSnapshot=await Effect.runPromise(parallel.snapshot());
    const beforeParallel=facts().length;
    await Promise.all(["ses_child","ses_nested"].map(sessionID=>Effect.runPromise(parallelSnapshot.execute({
      sessionID,call:{id:`parallel_${sessionID}`,name:"shell"},
    }))));
    const parallelFacts=facts().slice(beforeParallel);
    assert.ok(parallelFacts.every(fact=>!fact.missing));
    assert.deepEqual(parallelFacts.flatMap(fact=>fact.files.map(file=>file.path)).sort(),["ses_child.rs","ses_nested.rs"]);
    assert.ok(enumerations>10);
    await Effect.runPromise(Scope.close(scope,Exit.succeed(undefined)));
  } finally {await rm(directory,{recursive:true,force:true});}
});
