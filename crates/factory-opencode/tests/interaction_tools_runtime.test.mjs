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
