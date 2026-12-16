// Optional native-loader regression: no server, model call or database.
// Run with the pinned CLI in BUN_BE_BUN mode after frozen-lockfile install.
import assert from "node:assert/strict";
import { test } from "node:test";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { NodeServices } from "@effect/platform-node";
import { ConfigDiscovery } from "@opencode/core/config/discovery";
import { Config } from "@opencode/core/config";
import { App } from "@opencode/core/app";
import { Bus } from "@opencode/core/bus";
import { Credential } from "@opencode/core/credential";
import { Watcher } from "@opencode/core/filesystem/watcher";
import { WellKnown } from "@opencode/core/wellknown";
import { Location } from "@opencode/core/location";
import { FSUtil } from "@opencode/util/fs-util";
import { Global } from "@opencode/util/global";
import { AppProcess } from "@opencode/util/process";
import { Context, Effect, Layer, Stream } from "effect";
import { ensurePluginRuntime } from "@opencode/plugin/runtime";
import { Host } from "@opencode/plugin/host";
import { pathToFileURL } from "node:url";
import { contains, scopedDiscovery } from "./scope.js";

test("native discovery keeps private and repo sources and ignores hostile ancestors and system config", async () => {
  const temp = await fs.mkdtemp(path.join(process.env.TMPDIR ?? os.tmpdir(), "yf-config-scope-"));
  try {
    const repo = path.join(temp, "repo");
    const directory = path.join(repo, "packages/web");
    const config = path.join(temp, "private/config/opencode");
    const home = path.join(temp, "private/home");
    for (const root of [temp, repo, config, home]) {
      await fs.mkdir(path.join(root, ".opencode/agents"), { recursive: true });
      await fs.mkdir(path.join(root, ".opencode/skills/skill"), { recursive: true });
    }
    await fs.mkdir(directory, { recursive: true });
    await fs.writeFile(path.join(temp, "opencode.json"), "invalid external JSON must never be parsed");
    await fs.writeFile(path.join(temp, ".opencode/opencode.jsonc"), "also invalid");
    await fs.writeFile(path.join(repo, "opencode.jsonc"), '{"snapshots":false}');
    await fs.writeFile(path.join(repo, ".opencode/opencode.json"), '{"agents":{"reviewer":{"system":"repo"}}}');
    await fs.writeFile(path.join(config, "opencode.jsonc"), '{"default_agent":"build"}');
    const discover = (project) => Effect.gen(function* () {
      const actual = yield* FSUtil.Service;
      return yield* ConfigDiscovery.discover({ project, system: false, claude: project }).pipe(
        Effect.provideService(FSUtil.Service, scopedDiscovery(actual, repo, () => Effect.succeed([]))),
        Effect.provideService(Global.Service, { home, config }),
        Effect.provideService(Location.Service, { directory, project: { id: "fixture", directory: repo } }),
      );
    }).pipe(Effect.provide(FSUtil.layer), Effect.provide(NodeServices.layer));
    for (let reload = 0; reload < 2; reload++) {
      const sources = await Effect.runPromise(discover(true));
      assert.equal(sources.global, config);
      assert.equal(sources.system, undefined);
      assert(sources.direct.includes(path.join(repo, "opencode.jsonc")));
      assert(sources.project.some((entry) => entry.path === path.join(repo, ".opencode") && entry.present));
      assert(!sources.direct.includes(path.join(temp, "opencode.json")));
      assert(!sources.project.some((entry) => entry.path === path.join(temp, ".opencode")));
      assert(!sources.claude.includes(path.join(temp, ".claude")));
      assert(!sources.agents.includes(path.join(temp, ".agents")));
    }
    const central = await Effect.runPromise(discover(false));
    assert.equal(central.global, config);
    assert.equal(central.system, undefined);
    assert.deepEqual(central.direct, []);
    assert.deepEqual(central.project, []);
    const readPaths = [];
    const entries = await Effect.runPromise(Effect.scoped(Effect.gen(function* () {
      const actual = yield* FSUtil.Service;
      const bounded = scopedDiscovery(actual, repo, () => Effect.succeed([]));
      bounded.readFileStringSafe = (file) => {
        assert(contains(repo, file) || contains(config, file), `external configuration read: ${file}`);
        readPaths.push(file);
        return actual.readFileStringSafe(file);
      };
      // Only infrastructure dependencies are fakes. The actual native parser,
      // precedence, config entries and discovery use the real files above.
      const layer = Config.layer({ project: true, system: false, claude: true }).pipe(
        Layer.provide(Layer.succeed(FSUtil.Service, bounded)),
        Layer.provide(Layer.succeed(Global.Service, { home, config })),
        Layer.provide(Layer.succeed(Location.Service, { directory, project: { id: "fixture", directory: repo } })),
        Layer.provide(Layer.succeed(App.Service, { name: "cli", version: "2.4.1", channel: "latest" })),
        Layer.provide(Layer.succeed(Credential.Service, {})),
        Layer.provide(Layer.succeed(AppProcess.Service, {})),
        Layer.provide(Layer.succeed(Bus.Service, { publish: () => Effect.void, subscribe: () => Stream.never })),
        Layer.provide(Layer.succeed(Watcher.Service, { subscribe: () => Effect.succeed(Stream.never) })),
        Layer.provide(Layer.succeed(WellKnown.Service, { entries: () => Effect.succeed([]), snapshot: () => [] })),
      );
      const context = yield* Layer.build(layer);
      return yield* Context.get(context, Config.Service).entries();
    }).pipe(Effect.provide(FSUtil.layer), Effect.provide(NodeServices.layer))));
    assert(entries.some((entry) => entry.type === "document" && entry.info.snapshots === false));
    assert(entries.some((entry) => entry.type === "document" && entry.info.agents?.reviewer?.system === "repo"));
    assert(entries.some((entry) => entry.type === "document" && entry.info.default_agent === "build"));
    assert(entries.some((entry) => entry.type === "directory" && entry.path === path.join(repo, ".opencode")));
    assert(!readPaths.includes(path.join(temp, "opencode.json")));
    assert.equal(await fs.readFile(path.join(temp, "opencode.json"), "utf8"), "invalid external JSON must never be parsed");
  } finally {
    await fs.rm(temp, { recursive: true, force: true });
  }
});

test("Factory plugins outside node_modules still use the native host runtime", async () => {
  const temp = await fs.mkdtemp(path.join(process.env.TMPDIR ?? os.tmpdir(), "yf-plugin-scope-"));
  try {
    const file = path.join(temp, "build-cache.mjs");
    await fs.copyFile(new URL("../../factory-runner/src/build_cache.js", import.meta.url), file);
    ensurePluginRuntime();
    const module = await Host.load(pathToFileURL(file).href);
    assert.equal(module.default.id, "yoloforge.build-cache");
    assert.equal(typeof module.default.setup, "function");
  } finally {
    await fs.rm(temp, { recursive: true, force: true });
  }
});

test("the Bun host cannot import dotenv or preload configuration from its working directory", async () => {
  const temp = await fs.mkdtemp(path.join(process.env.TMPDIR ?? os.tmpdir(), "yf-bun-scope-"));
  try {
    const own = path.join(temp, "own");
    const foreign = path.join(temp, "foreign");
    const home = path.join(temp, "home");
    for (const directory of [own, foreign, home]) await fs.mkdir(directory);
    await fs.copyFile(new URL("./bunfig.toml", import.meta.url), path.join(own, "bunfig.toml"));
    await fs.copyFile(new URL("./tsconfig.json", import.meta.url), path.join(own, "tsconfig.json"));
    await fs.writeFile(path.join(foreign, ".env"), "YF_FOREIGN_DOTENV=external\n");
    await fs.writeFile(path.join(foreign, "bunfig.toml"), 'preload = ["./foreign.mjs"]\n');
    await fs.writeFile(path.join(foreign, "foreign.mjs"), "globalThis.foreignPreload = true;\n");
    await fs.writeFile(path.join(own, "inspect.mjs"),
      'console.log(JSON.stringify({ dotenv: process.env.YF_FOREIGN_DOTENV ?? null, preload: globalThis.foreignPreload ?? false }));');
    const child = Bun.spawn([
      process.execPath, "--no-env-file", "--no-install",
      `--config=${path.join(own, "bunfig.toml")}`, `--tsconfig-override=${path.join(own, "tsconfig.json")}`,
      path.join(own, "inspect.mjs"),
    ], {
      cwd: foreign,
      env: { ...process.env, BUN_BE_BUN: "1", HOME: home, USERPROFILE: home, XDG_CONFIG_HOME: home },
      stdout: "pipe", stderr: "pipe",
    });
    const [stdout, stderr, status] = await Promise.all([
      new Response(child.stdout).text(), new Response(child.stderr).text(), child.exited,
    ]);
    assert.equal(status, 0, stderr);
    assert.deepEqual(JSON.parse(stdout), { dotenv: null, preload: false });
  } finally {
    await fs.rm(temp, { recursive: true, force: true });
  }
});
