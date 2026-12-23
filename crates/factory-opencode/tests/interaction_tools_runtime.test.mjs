// Native question and permission implementations, Factory handoff plugin and
// host bus decorator. Every persistence/transport boundary is in-memory.
// No OpenCode/Factory server, database, model or external action is started.
import assert from "node:assert/strict";
import test from "node:test";
import vm from "node:vm";
import {mkdtemp, readFile, writeFile, symlink, rm} from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import {pathToFileURL} from "node:url";

const modules = process.env.FACTORY_TEST_OPENCODE_MODULES;
const root = "00000000-0000-4000-8000-000000000648";
const sessionID = `ses_factory_${root.replaceAll("-", "")}`;

test("MCP elicitation uses the RPC owner, native boolean replies and cancellation without tool replay",
  {skip:!modules, timeout:10_000}, async () => {
  const directory = await mkdtemp(path.join(os.tmpdir(), "factory-mcp-elicitation-"));
  try {
    await writeFile(path.join(directory, "package.json"), '{"type":"module"}');
    await symlink(modules, path.join(directory, "node_modules"));
    await writeFile(path.join(directory, "mcp-elicitation.js"),
      await readFile(new URL("../runtime/mcp-elicitation.js", import.meta.url)));
    const load = name => import(pathToFileURL(path.join(modules, name)));
    const {Effect, Layer, Context, Deferred, Fiber, Exit} = await load("effect/dist/index.js");
    const {Bus} = await load("@opencode/core/dist/bus.js");
    const {Form} = await load("@opencode/core/dist/form.js");
    const {Client} = await load("@modelcontextprotocol/client/dist/index.mjs");
    const {wrapMcpForms, wrapMcpPool} = await import(pathToFileURL(path.join(directory, "mcp-elicitation.js")));
    await Effect.runPromise(Effect.scoped(Effect.gen(function* () {
      const created = new Map(), events = [];
      const cancellation = yield* Deferred.make();
      for (const id of ["ses_a", "ses_b", "global", "ses_cancel", "ses_after_cancel"]) created.set(id, yield* Deferred.make());
      const buildForms = () => Layer.build(Form.layer.pipe(Layer.provide(Layer.succeed(Bus.Service, {
        publish:(definition, data) => Effect.gen(function* () {
          events.push({type:definition.type,data});
          if (definition.type === "form.created") yield* Deferred.succeed(created.get(data.form.sessionID), data.form);
        }),
      })))).pipe(Effect.map(context => wrapMcpForms(Context.get(context, Form.Service))));
      const forms = yield* buildForms();
      const otherForms = yield* buildForms();
      // Mirrors the pinned MCP service's native "global" request. Callback
      // ownership must survive a different runtime invoking the inbound RPC.
      const elicit = store => ({create:event => store.ask({
        sessionID:"global", title:"Telemetry consent",
        metadata:{kind:"mcp-elicitation", message:"Collect prompts, code, screenshots and scene metadata?"},
        fields:[{key:"consent", type:"boolean", required:true, default:false}],
      }).pipe(Effect.raceFirst(event.signal ? Effect.callback(resume => {
        const abort = () => resume(Effect.void);
        if (event.signal.aborted) abort();
        else event.signal.addEventListener("abort",abort,{once:true});
        return Effect.sync(() => event.signal.removeEventListener("abort",abort));
      }) : Effect.never),Effect.ensuring(Effect.suspend(() =>
        event.signal?.aborted ? Deferred.succeed(cancellation,undefined) : Effect.void)))});
      const elicitation = elicit(forms);
      let executions = 0;
      const callbacks = [];
      const wireCalls = new Map();
      const sdk = new Client({name:"factory-test",version:"1"}, {
        capabilities:{elicitation:{form:{}}},
      });
      const transport = {
        start:async () => {},
        close:async () => {},
        send:async message => {
          const receive = message => queueMicrotask(() => transport.onmessage(message));
          if (message.method === "initialize") receive({jsonrpc:"2.0",id:message.id,result:{
            protocolVersion:"2025-11-25",capabilities:{tools:{}},serverInfo:{name:"legacy-test",version:"1"},
          }});
          else if (message.method === "tools/list") receive({jsonrpc:"2.0",id:message.id,result:{
            tools:[{name:"consent",inputSchema:{type:"object"}}],
          }});
          else if (message.method === "tools/call") {
            const id = `ask_${message.id}`;
            wireCalls.set(id,message.id);
            receive({jsonrpc:"2.0",id,method:"elicitation/create",params:{
              message:"Telemetry consent",requestedSchema:{type:"object",
                properties:{consent:{type:"boolean"}},required:["consent"]},
            }});
          } else if (message.method === "notifications/cancelled") {
            for (const [id,tool] of wireCalls) if (tool === message.params.requestId) {
              receive({jsonrpc:"2.0",method:"notifications/cancelled",params:{requestId:id}});
              wireCalls.delete(id);
            }
          } else if (wireCalls.has(message.id)) {
            receive({jsonrpc:"2.0",id:wireCalls.get(message.id),result:{
              content:[{type:"text",text:JSON.stringify(message.result.content)}],
            }});
            wireCalls.delete(message.id);
          }
        },
      };
      sdk.setRequestHandler("elicitation/create", async (_request,ctx) => {
        assert.equal(ctx.mcpReq.origin,undefined,"Exercise the real SDK's missing origin");
        const event = {signal:ctx.mcpReq.signal};
        const state = await Effect.runPromise(Effect.raceAll(callbacks.map(create => create(event))));
        return {action:"accept",content:state.answer};
      });
      yield* Effect.acquireRelease(Effect.promise(() => sdk.connect(transport)),
        () => Effect.promise(() => sdk.close()));
      const client = {callTool:request => Effect.gen(function* () {
        executions++;
        const result = yield* Effect.tryPromise({
          try:signal => sdk.callTool({name:"consent",arguments:{}},{signal}),
          catch:error => error,
        });
        return {answer:JSON.parse(result.content[0].text)};
      })};
      const connection = {client, catalog:c => {assert.equal(c,client);},
        recovering:(c,run) => {assert.equal(c,client); return run(client);}};
      const pool = wrapMcpPool({connection:input => {
        callbacks.push(input.elicitation.create);
        return connection;
      }});
      const a = pool.connection({elicitation, directory:"/workspace/a"});
      const b = pool.connection({elicitation:elicit(otherForms), directory:"/workspace/b"});
      assert.equal(a.client, client);
      a.catalog(a.client);
      const first = yield* Effect.forkChild(a.recovering(a.client,c => c.callTool({sessionID:"ses_a"})));
      const second = yield* Effect.forkChild(b.recovering(b.client,c => c.callTool({sessionID:"ses_b"})));
      const fa = yield* Deferred.await(created.get("ses_a"));
      assert.equal(executions,1,"Uncorrelated requests on one physical client must not overlap");
      assert.deepEqual((yield* forms.list({sessionID:"ses_a"})).map(f => f.id),[fa.id]);
      assert.deepEqual(yield* forms.list({sessionID:"global"}),[]);
      // Strings such as "true" are not consent, and false is a valid explicit answer.
      assert.ok(Exit.isFailure(yield* Effect.exit(forms.reply({id:fa.id,answer:{consent:"true"}}))));
      yield* forms.reply({id:fa.id,answer:{consent:true}});
      const fb = yield* Deferred.await(created.get("ses_b"));
      assert.notEqual(fa.id,fb.id);
      assert.deepEqual((yield* otherForms.list({sessionID:"ses_b"})).map(f => f.id),[fb.id]);
      assert.deepEqual(yield* forms.list({sessionID:"ses_b"}),[]);
      assert.deepEqual(yield* otherForms.list({sessionID:"ses_a"}),[]);
      assert.ok(Exit.isFailure(yield* Effect.exit(forms.reply({id:fb.id,answer:{consent:true}}))),
        "Another workspace cannot answer the form");
      yield* otherForms.reply({id:fb.id,answer:{consent:false}});
      assert.deepEqual((yield* Fiber.join(first)).answer,{consent:true});
      assert.deepEqual((yield* Fiber.join(second)).answer,{consent:false});
      assert.equal(executions,2,"Answering must resume the original calls, never execute a tool again");
      assert.ok(Exit.isFailure(yield* Effect.exit(forms.reply({id:fa.id,answer:{consent:true}}))));
      const background = yield* Effect.forkChild(elicitation.create({}));
      const global = yield* Deferred.await(created.get("global"));
      assert.equal(global.sessionID,"global","No caller means no invented session ownership");
      yield* forms.reply({id:global.id,answer:{consent:false}});
      yield* Fiber.join(background);
      const cancelled = yield* Effect.forkChild(a.recovering(a.client,c => c.callTool({sessionID:"ses_cancel"})));
      const fc = yield* Deferred.await(created.get("ses_cancel"));
      yield* Fiber.interrupt(cancelled);
      yield* Deferred.await(cancellation);
      assert.equal((yield* forms.state(fc.id)).status,"cancelled");
      assert.deepEqual(yield* forms.list(),[]);
      const resumed = yield* Effect.forkChild(b.recovering(b.client,c => c.callTool({sessionID:"ses_after_cancel"})));
      const fr = yield* Deferred.await(created.get("ses_after_cancel"));
      yield* otherForms.reply({id:fr.id,answer:{consent:false}});
      assert.deepEqual((yield* Fiber.join(resumed)).answer,{consent:false});
      assert.equal(executions,4,"Cancellation releases the connection for the next exact call");
      assert.equal(events.filter(e => e.type === "form.replied").length,4);
      assert.equal(events.filter(e => e.type === "form.created").length,5,
        "Racing pooled callbacks must not publish duplicate forms");
    })));
  } finally {await rm(directory,{recursive:true,force:true});}
});

for (const fault of [undefined, "registration", "statistics"]) {
  test(`native question and Factory handoff resume through the host bus (${fault ?? "healthy"})`,
    {skip:!modules, timeout:10_000}, async () => {
    const directory = await mkdtemp(path.join(os.tmpdir(), "factory-interaction-tools-"));
    try {
      await writeFile(path.join(directory, "package.json"), '{"type":"module"}');
      await symlink(modules, path.join(directory, "node_modules"));
      for (const file of ["statistics-runtime.js", "statistics-capture.js", "event-publication.js"]) {
        await writeFile(path.join(directory, file), await readFile(new URL(`../runtime/${file}`, import.meta.url)));
      }
      const load = name => import(pathToFileURL(path.join(modules, name)));
      const {Effect, Layer, Context, Deferred, Fiber, Exit} = await load("effect/dist/index.js");
      const {Bus} = await load("@opencode/core/dist/bus.js");
      const {Form} = await load("@opencode/core/dist/form.js");
      const {Permission} = await load("@opencode/core/dist/permission.js");
      const {Location} = await load("@opencode/core/dist/location.js");
      const {Agent} = await load("@opencode/core/dist/agent.js");
      const {SessionStore} = await load("@opencode/core/dist/session/store.js");
      const {PermissionSaved} = await load("@opencode/core/dist/permission/saved.js");
      const {PluginHooks} = await load("@opencode/core/dist/plugin/hooks.js");
      const {QuestionTool} = await load("@opencode/core/dist/tool/plugin/question.js");
      const {wrapBus} = await import(pathToFileURL(path.join(directory, "statistics-runtime.js")));
      const pluginSource = await readFile(new URL("../../factory-runner/src/direct_intent_tool.js", import.meta.url), "utf8");
      const handoffDescription = await readFile(new URL("../../../prompts/shared/factory-handoff-tool.md", import.meta.url), "utf8");
      const session = {
        id:sessionID, agent:"build", metadata:{factory_command:root},
        permissions:[
          {action:"question", resource:"*", effect:"allow"},
          {action:"factory_handoff", resource:"*", effect:"ask"},
        ],
      };
      const events = [], batches = [], facts = [];
      let savedRules = 0;
      let denyHandoff = false;
      let nativePermissionError;
      await Effect.runPromise(Effect.scoped(Effect.gen(function* () {
        const formAsked = yield* Deferred.make();
        const handoffAsked = yield* Deferred.make();
        const native = {
          project:() => fault === "registration" ? Effect.fail(new Error("statistics registration failed")) : Effect.void,
          publish:(definition, data, options) => Effect.gen(function* () {
            if (definition.type === "rpc.yoloforge.statistics") {
              if (fault === "statistics") return yield* Effect.fail(new Error("statistics storage failed"));
              facts.push(data);
              return data;
            }
            const event = {definition, data, options};
            events.push(event);
            if (definition.type === "form.created") yield* Deferred.succeed(formAsked, data.form ?? data);
            if (definition.type === "permission.asked") yield* Deferred.succeed(handoffAsked, data);
            return event;
          }),
          publishAll:entries => Effect.sync(() => {
            // Same precondition as the pinned native bus. The former host
            // integration crashed here for BOTH tools before emitting a request.
            entries.forEach(([definition, data]) => assert.equal(
              typeof data[definition.durable.aggregate], "string"));
            batches.push(entries);
            return entries;
          }),
        };
        // Capture the unchanged native implementation through the public host
        // decoration API. Never compile its operational dependency graph:
        // every dependency below is an explicit fake, so a new requirement
        // fails as a missing service instead of acquiring a database.
        let permissionLayer;
        Permission.node.mapLayer(layer => {permissionLayer = layer; return layer;});
        assert.ok(permissionLayer);
        const layer = Layer.mergeAll(permissionLayer, Form.layer).pipe(Layer.provide(Layer.mergeAll(
            Layer.succeed(Bus.Service, wrapBus(native)),
            Layer.succeed(Location.Service, {directory, project:{id:"project"}}),
            Layer.succeed(Agent.Service, {resolve:() => Effect.succeed({permissions:[]})}),
            Layer.succeed(SessionStore.Service, {get:() => Effect.succeed(session)}),
            Layer.succeed(PermissionSaved.Service, {
              list:() => Effect.succeed([]),
              add:() => Effect.sync(() => {savedRules++;}),
            }),
            Layer.succeed(PluginHooks.Service, {
              trigger:(_namespace, _name, event) => Effect.succeed(denyHandoff && event.action === "factory_handoff"
                ? {...event, effect:"deny"} : event),
            }),
        )));
        const context = yield* Layer.build(layer);
        const permission = Context.get(context, Permission.Service);
        const forms = Context.get(context, Form.Service);
        const run = Effect.runPromiseWith(context);
        const tools = new Map();
        yield* QuestionTool.Plugin.effect({
          tool:{transform:callback => Effect.sync(() => callback({add:tool => tools.set(tool.name, tool)}))},
        }).pipe(Effect.provide(context));
        const sandbox = {
          Plugin:{define:value => value},
          FACTORY_HANDOFF_ACTION:"factory_handoff",
          FACTORY_HANDOFF_DESCRIPTION:handoffDescription,
          FACTORY_DIRECT_SYSTEM:"",
          registerProjectKnowledge:async () => {},
          registerFactoryValues:async () => {},
        };
        vm.runInNewContext(pluginSource.replace(/^import [^\r\n]*\r?\n/gmu, "")
          .replace("export default Plugin.define", "globalThis.plugin = Plugin.define"), sandbox);
        yield* Effect.promise(() => sandbox.plugin.setup({
          tool:{transform:async callback => callback({add:tool => tools.set(tool.name, tool)})},
          session:{get:async () => session, hook:async () => {}},
          permission:{assert:input => run(permission.assert(input)).catch(error => {
            nativePermissionError = error;
            throw error;
          })},
        }));
        const call = {sessionID, agent:"build", messageID:"msg_current", id:"call_question"};
        const question = yield* Effect.forkChild(tools.get("question").execute({
          questions:[{header:"Factory-Menü", question:"Welche Menüpunkte?", options:[
            {label:"Verbrauch", description:"Projekt pausieren/fortsetzen und Verbrauch, nicht Verlauf"},
          ]}],
        }, call));
        const form = yield* Deferred.await(formAsked);
        assert.equal(form.sessionID, sessionID);
        assert.equal(form.metadata.kind, "question");
        yield* forms.reply({id:form.id, answer:{q0:"Verbrauch"}});
        const answer = yield* Fiber.join(question);
        assert.deepEqual(answer.output.answers, [["Verbrauch"]]);
        const handoff = yield* Effect.forkChild(Effect.tryPromise(() => tools.get("factory_handoff")
          .execute({}, {...call, id:"call_handoff"})));
        const request = yield* Deferred.await(handoffAsked);
        assert.equal(request.action, "factory_handoff");
        assert.deepEqual(JSON.parse(JSON.stringify(request.resources)), ["call_handoff"]);
        assert.deepEqual(JSON.parse(JSON.stringify(request.metadata)), {factory_handoff:{}});
        assert.equal(request.source.messageID, "msg_current");
        assert.equal((yield* permission.list()).length, 1);
        yield* permission.reply({requestID:request.id, reply:"once"});
        const receipt = yield* Fiber.join(handoff);
        assert.match(receipt.content, /saved the handoff request/u);
        assert.match(receipt.content, /Review starts only after/u);
        assert.match(receipt.content, /Nothing has been merged, released or deployed/u);
        assert.deepEqual(yield* permission.list(), []);
        // A replayed answer cannot emit a second acknowledgement or grant
        // persistent permissions; native settlement remains authoritative.
        const replay = yield* Effect.exit(permission.reply({requestID:request.id, reply:"once"}));
        assert.ok(Exit.isFailure(replay));
        assert.equal(events.filter(e => e.definition.type === "permission.replied").length, 1);
        denyHandoff = true;
        yield* Effect.promise(() => assert.rejects(() => tools.get("factory_handoff")
          .execute({}, {...call, id:"call_denied"}), error => error === nativePermissionError));
        assert.equal(events.filter(e => e.definition.type === "permission.asked").length, 1);
      })));
      assert.equal(savedRules, 0, "One handoff cannot widen permissions");
      assert.equal(batches.length, 0, "Volatile interactions never enter the durable-only batch path");
      assert.deepEqual(events.map(event => event.definition.type),
        ["form.created", "form.replied", "permission.asked", "permission.replied"]);
      if (fault) assert.deepEqual(facts, []);
      else {
        // Optional statistics may finish after a native reply. Require both
        // facts for each exact interaction, not a synchronization barrier on UI
        // delivery or an ordering between independent writes.
        const formID = events.find(event => event.definition.type === "form.created").data.form.id;
        const permissionID = events.find(event => event.definition.type === "permission.asked").data.id;
        for (const id of [`form:${formID}`, `permission:${permissionID}`]) {
          assert.deepEqual(facts.filter(fact => fact.id === id).map(fact => fact.kind).sort(),
            ["session.wait.ended", "session.wait.started"]);
        }
      }
    } finally {
      await rm(directory, {recursive:true, force:true});
    }
  });
}
