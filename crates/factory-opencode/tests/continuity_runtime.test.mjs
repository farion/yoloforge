// Real pinned SessionRestart, fake services only. No database or server starts.
import assert from "node:assert/strict";
import test from "node:test";
import {readFile, mkdtemp, writeFile, symlink, rm} from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import {pathToFileURL} from "node:url";

const modules = process.env.FACTORY_TEST_OPENCODE_MODULES;
const load = file => import(pathToFileURL(path.join(modules, file)).href);

test("managed host binds before recovery and reconciles before exposing observations", async () => {
  const source = await readFile(new URL("../runtime/server.js", import.meta.url), "utf8");
  assert.ok(source.includes('import { SessionRestart } from "@opencode/core/session/execution/restart"'));
  const bind = source.indexOf("yield* NodeHttpServer.make");
  const recovery = source.indexOf("yield* Context.get(context, SessionRestart.Service).resumeSuspendedSessions");
  const serve = source.indexOf("yield* server.serve");
  assert.ok(bind > 0 && recovery > bind && serve > recovery);
  assert.ok(source.includes("Context.get(context, FactoryContinuity).read(session)"));
  assert.ok(source.includes("continuityOverride,"));
  assert.ok(source.includes("conversationOrderOverride(options.database)"),
    "native-order observation must retain the host's durable database configuration");
});

test("native recovery reattaches all roles once, preserves interactions and bounds repeated crashes",
  {skip:!modules}, async () => {
  const {Effect, Layer, Schema} = await load("effect/dist/index.js");
  const {PublicSessionMessage} = await load("@opencode/protocol/dist/groups/message.js");
  const {LayerNode} = await load("@opencode/util/dist/effect/layer-node.js");
  const {SessionRestart} = await load("@opencode/core/dist/session/execution/restart.js");
  const {SessionStore} = await load("@opencode/core/dist/session/store.js");
  const {SessionExecution} = await load("@opencode/core/dist/session/execution.js");
  const {Session} = await load("@opencode/core/dist/session.js");
  const {Bus} = await load("@opencode/core/dist/bus.js");
  const {Job} = await load("@opencode/core/dist/job.js");
  const {Instance} = await load("@opencode/core/dist/instance/service.js");
  const {Database} = await load("@opencode/core/dist/database/database.js");
  const {Shell} = await load("@opencode/core/dist/shell.js");
  const directory = await mkdtemp(path.join(os.tmpdir(), "factory-continuity-"));
  await writeFile(path.join(directory, "package.json"), '{"type":"module"}');
  await symlink(modules, path.join(directory, "node_modules"));
  await writeFile(path.join(directory, "continuity.js"),
    await readFile(new URL("../runtime/continuity.js", import.meta.url)));
  await writeFile(path.join(directory, "conversation-order.js"),
    await readFile(new URL("../runtime/conversation-order.js", import.meta.url)));
  const {FactoryContinuity, continuityOverride, decorateOrderDatabase, conversationOrderOverride} = await import(pathToFileURL(path.join(directory, "continuity.js")));
  const configured = {path:"opencode.db"};
  const decorated = {}, replacement = {};
  const calls = [];
  assert.equal(conversationOrderOverride(configured, {
    configured: options => {
      calls.push(options);
      return {mapLayer: decorate => {
        assert.equal(decorate,decorateOrderDatabase);
        return decorated;
      }};
    },
    node: {replace: provider => {
      assert.equal(provider,decorated);
      return replacement;
    }},
  }), replacement);
  assert.deepEqual(calls,[configured],
    "the database observer must decorate configured persistence, never the default in-memory node");
  const database = {db:{select:() => query, all:sql => {
    assert.match(sql, /SELECT id,seq FROM session_message/);
    return Effect.succeed([{id:"msg_late",seq:47},{id:"msg_old",seq:0}]
      .filter(row => sql.includes(Buffer.from(row.id).toString("hex"))));
  }}};
  const roles = ["chat", "implementer", "reviewer", "orchestrator", "read_only"];
  const turns = new Map([...roles, "completed", "stopped", "paused"].map(role => [role, {
    claimed:roles.includes(role), attempts:0, resumes:0,
    questions:role === "chat" ? ["question-1"] : [],
    permissions:role === "read_only" ? ["approval-1"] : [],
    history:["delivered-original-prompt", "completed-tool-result"],
  }]));
  const original = structuredClone(turns);
  const active = new Set(), notices = [], exhausted = [];
  const wireMessages = [
    {id:"msg_old",type:"user",text:"Original",files:[],time:{created:123}},
    {id:"msg_late",type:"user",text:"Later",files:[],time:{created:456}},
  ];
  const messages = input => {
      if (input.cursor) {
        assert.deepEqual(input.cursor, {id:"msg_old",direction:"next"});
        return Effect.succeed([Schema.decodeUnknownSync(PublicSessionMessage)(wireMessages[1])]);
      }
      assert.deepEqual(input, {sessionID:"ses_test", order:"asc", limit:17});
      return Effect.succeed(wireMessages.map(wire => Schema.decodeUnknownSync(PublicSessionMessage)(wire)));
  };
  const store = {
    messages:() => Effect.die("archive must use the native public projection, not raw storage domain values"),
    get:id => Effect.succeed(turns.has(id) || id === "ses_test" ? {id} : undefined),
    listSuspended:() => Effect.succeed([...turns].filter(([,t]) => t.claimed).map(([id]) => id)),
    releaseOrphanedChildClaims:() => Effect.void,
    countResume:id => Effect.sync(() => {
      const turn = turns.get(id);
      return turn?.claimed ? ++turn.attempts : undefined;
    }),
    release:id => Effect.sync(() => { turns.get(id).claimed = false; }),
  };
  // The native history reader sees no incomplete assistant calls. The completed
  // tool above must stay in history; no tool, SQL engine or external action runs.
  const query = {
    from:() => query, where:() => query, orderBy:() => query, limit:() => query,
    get:() => Effect.succeed(undefined), all:() => Effect.succeed([]),
  };
  const execution = {
    get active() { return Effect.succeed(new Set(active)); },
    isActive:id => Effect.succeed(active.has(id)),
    resume:id => Effect.sync(() => {
      assert.equal(active.has(id), false, "no parallel execution of the same session");
      active.add(id);
      turns.get(id).resumes++;
    }),
    wake:() => Effect.die("recovery must not wake unrelated completed/stopped sessions"),
  };
  const bus = {publish:(definition, data, options) => Effect.gen(function* () {
    if (options?.commit) yield* options.commit();
    if (data.error) exhausted.push(data);
    else notices.push({type:definition.type, ...data});
  })};
  const boot = () => Effect.runPromise(Effect.gen(function* () {
    const continuity = yield* FactoryContinuity;
    assert.deepEqual(yield* continuity.order("ses_test",["msg_old","msg_late"]),{msg_late:47,msg_old:0});
    assert.deepEqual(yield* continuity.archive({sessionID:"ses_test",order:"asc",limit:17}), {
      data:wireMessages,
      positions:{msg_late:47,msg_old:0},cursor:{next:null},
    });
    assert.equal(yield* continuity.archive({sessionID:"ses_removed",order:"asc",limit:17}), undefined);
    assert.deepEqual(yield* continuity.archive({sessionID:"ses_test",order:"asc",limit:17,
      cursor:{id:"msg_old",direction:"next"}}), {
      data:[wireMessages[1]], positions:{msg_late:47},cursor:{next:null},
    });
    const missingAnchor = yield* Effect.exit(continuity.archive({sessionID:"ses_test",order:"asc",limit:17,
      cursor:{id:"msg_removed",direction:"next"}}));
    assert.equal(missingAnchor._tag, "Failure", "a lost source boundary cannot silently complete an archive");
    assert.deepEqual(new Set(yield* continuity.pending),
      new Set([...turns].filter(([,turn]) => turn.claimed).map(([id]) => id)));
    assert.deepEqual(yield* continuity.read("completed"), {claimed:false, active:false});
    assert.deepEqual(yield* continuity.read("paused"), {claimed:false, active:false});
    for (const role of roles) {
      assert.deepEqual(yield* continuity.read(role), {claimed:turns.get(role).claimed, active:active.has(role)});
    }
    const restart = yield* SessionRestart.Service;
    yield* restart.resumeSuspendedSessions;
    // Let native forks acquire execution; sweeping again must not duplicate them.
    yield* Effect.yieldNow;
    yield* restart.resumeSuspendedSessions;
    yield* Effect.yieldNow;
  }).pipe(
    // Compile the actual host override as a root, exactly as createRoutes does.
    // Private dependencies must remain wired and no second owner may be built.
    Effect.provide(LayerNode.compile(LayerNode.group([SessionRestart.node]), {replacements:[
      continuityOverride,
      SessionStore.node.replace(Layer.succeed(SessionStore.Service, store)),
      SessionExecution.node.replace(Layer.succeed(SessionExecution.Service, execution)),
      Bus.node.replace(Layer.succeed(Bus.Service, bus)),
      Job.node.replace(Layer.succeed(Job.Service, {pendingBackground:Effect.succeed([])})),
      Session.node.replace(Layer.succeed(Session.Service, {messages,synthetic:() => Effect.die("never resend a prompt")})),
      Instance.node.replace(Layer.succeed(Instance.Service, {})),
      Database.node.replace(Database.node.mapLayer(() => decorateOrderDatabase(Layer.succeed(Database.Service, database)))),
      Shell.daemonNode.replace(Layer.empty),
    ]})),
    Effect.scoped,
  ));
  try {
    await boot();
    for (const role of roles) assert.equal(turns.get(role).resumes, 1, role);
    // Simulate process death: volatile owners vanish, durable claims/history stay.
    active.clear();
    await boot();
    for (const role of roles) assert.equal(turns.get(role).resumes, 2, role);
    for (let attempt = 3; attempt <= 11; attempt++) {
      active.clear();
      await boot();
    }
    assert.equal(exhausted.length, roles.length);
    await boot();
    for (const [id, turn] of turns) {
      assert.equal(turn.resumes, roles.includes(id) ? 10 : 0, id);
      assert.deepEqual(turn.questions, original.get(id).questions);
      assert.deepEqual(turn.permissions, original.get(id).permissions);
      assert.deepEqual(turn.history, original.get(id).history);
    }
    assert.equal(notices.length, roles.length * 10);
    assert.ok(exhausted.every(event => event.error.message.includes("will not be resumed automatically")));
  } finally {
    await rm(directory, {recursive:true, force:true});
  }
});
