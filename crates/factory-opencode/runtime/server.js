import { createServer } from "node:http";
import { realpath } from "node:fs/promises";
import { NodeServices, NodeHttpServer, NodeRuntime } from "@effect/platform-node";
import { Config } from "@opencode/core/config";
import { InstructionDiscovery } from "@opencode/core/instruction-discovery";
import { Location } from "@opencode/core/location";
import { AbsolutePath } from "@opencode/core/schema";
import { App } from "@opencode/core/app";
import { Bus } from "@opencode/core/bus";
import { Credential } from "@opencode/core/credential";
import { Watcher } from "@opencode/core/filesystem/watcher";
import { WellKnown } from "@opencode/core/wellknown";
import { Automation } from "@opencode/core/automation";
import { SessionSearchBuild } from "@opencode/core/session/search-build";
import { FSUtil } from "@opencode/util/fs-util";
import { Global } from "@opencode/util/global";
import { AppProcess } from "@opencode/util/process";
import { makeLocationNode } from "@opencode/util/effect/app-node";
import { createRoutes } from "@opencode/server/routes";
import { RequestSite } from "@opencode/server/request-site";
import { isAllowedCorsOrigin } from "@opencode/server/cors";
import { ensurePluginRuntime } from "@opencode/plugin/runtime";
import { Context, Effect, Layer } from "effect";
import { HttpMiddleware, HttpRouter, HttpServerRequest, HttpServerResponse } from "effect/http";
import { discoveryRoot, scopedDiscovery, serverOptions, locationOptions } from "./scope.js";
import { nativePlugin } from "./native-runtime.js";
import { initializePluginRuntime } from "./plugin-runtime.js";
import { statisticsOverrides, statisticsLog } from "./statistics-runtime.js";

// Do not make an agent's later `opencode` invocations behave as Bun commands.
delete process.env.BUN_BE_BUN;
initializePluginRuntime(ensurePluginRuntime);
// Plugins live outside this runtime's node_modules tree. Keep access to the
// pinned core modules in the host, without installing duplicate core/effect
// packages into credential/config directories.
globalThis[Symbol.for("yoloforge.nativeProviderPlugin")] = nativePlugin;

const [mode, portText] = process.argv.slice(2);
const check = mode === "--check";
const port = check ? 4096 : Number(portText);
if ((!check && !["central", "repo"].includes(mode)) || !Number.isInteger(port) || port < 1 || port > 65535) {
  throw new Error("Usage: server.js central|repo <loopback-port>");
}
if (!check && (!process.env.OPENCODE_PASSWORD || !process.env.OPENCODE_CONFIG_DIR)) {
  throw new Error("Missing private OpenCode configuration or password");
}

const repo = mode !== "central";
// Use the native Config implementation and its native dependencies. Only its
// discovery filesystem and system-config option differ; parsing, precedence,
// substitutions, plugin registration and hot reload stay native.
const configuration = makeLocationNode({
  service: Config.Service,
  layer: Layer.unwrap(Effect.gen(function* () {
    const fs = yield* FSUtil.Service;
    const location = yield* Location.Service;
    const root = yield* fs.resolve(discoveryRoot(location));
    const directory = AbsolutePath.make(yield* fs.resolve(location.directory));
    const configWorkspace = repo ? directory : yield* Effect.promise(() => realpath(directory));
    const layer = Config.layer(locationOptions(process.env.OPENCODE_CONFIG_DIR, configWorkspace, repo));
    return Layer.provide(layer, Layer.merge(
      Layer.succeed(FSUtil.Service, scopedDiscovery(fs, root, () => Effect.succeed([]))),
      Layer.succeed(Location.Service, { ...location, directory }),
    ));
  })),
  deps: [App.node, Bus.node, Credential.node, Watcher.node, WellKnown.node, AppProcess.node,
    Location.node, FSUtil.node, Global.node],
});

const overrides = [
  ...statisticsOverrides,
  Config.node.replace(configuration),
  // Native instruction discovery already stops at project.directory. Its HOME
  // is our private HOME, so it cannot pick up the user's global instructions.
  InstructionDiscovery.node.replace(InstructionDiscovery.configured({ project: repo, claude: repo })),
];
const options = serverOptions(process.env, repo);
// The published server declaration's output union widens to `any`. Specify
// the native services consumed here, retaining all declared input services.
/** @type {Layer.Layer<
 * HttpRouter.HttpRouter | Automation.Service | SessionSearchBuild.Service,
 * Error,
 * import("effect/FileSystem").FileSystem | import("effect/Path").Path |
 * import("effect/http/Etag").Generator | import("effect/http/HttpPlatform").HttpPlatform
 * >} */
const routes = createRoutes(options, () => [`http://127.0.0.1:${port}`], overrides);
const program = Effect.gen(function* () {
  const context = yield* Layer.build(routes.pipe(Layer.provideMerge(NodeHttpServer.layerHttpServices)));
  yield* Effect.forkScoped(Context.get(context, Automation.Service).run);
  yield* Effect.forkScoped(Context.get(context, SessionSearchBuild.Service).run);
  const server = yield* NodeHttpServer.make(() => createServer(), { host: "127.0.0.1", port });
  /** @type {import("@opencode/server/process").Transform} */
  const protectSite = RequestSite.middleware(options);
  const nativeApp = Context.get(context, HttpRouter.HttpRouter).asHttpEffect();
  const app = Effect.gen(function* () {
    const request = yield* HttpServerRequest.HttpServerRequest;
    const url = new URL(request.url, "http://127.0.0.1");
    if (url.pathname !== "/factory-statistics") return yield* nativeApp;
    const authorization = `Basic ${Buffer.from(`opencode:${process.env.OPENCODE_PASSWORD}`).toString("base64")}`;
    if (request.method !== "GET" || request.headers.authorization !== authorization)
      return HttpServerResponse.empty({status:401});
    const session = url.searchParams.get("session");
    const after = Number(url.searchParams.get("after") ?? "0");
    if (!session || session.length>200 || !/^ses_[A-Za-z0-9_-]+$/u.test(session) || !Number.isSafeInteger(after) || after < 0)
      return HttpServerResponse.empty({status:400});
    return yield* Effect.tryPromise(() => statisticsLog(session,after)).pipe(
      Effect.map(value => HttpServerResponse.jsonUnsafe(value)),
      Effect.catchCause(() => Effect.succeed(HttpServerResponse.empty({status:503}))),
    );
  }).pipe(
    protectSite,
    HttpMiddleware.compression(),
    HttpMiddleware.cors({ allowedOrigins: (origin) => isAllowedCorsOrigin(origin, options), maxAge: 86400 }),
  );
  yield* server.serve(app).pipe(Effect.provide(context));
  yield* Effect.never;
}).pipe(Effect.scoped, Effect.provide(NodeServices.layer));

if (check) {
  console.log("Native OpenCode modules loaded; no server or database started.");
} else {
  NodeRuntime.runMain(program);
}
