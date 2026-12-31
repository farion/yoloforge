import assert from "node:assert/strict";
import { test } from "node:test";
import path from "node:path";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { contains, discoveryRoot, scopedDiscovery, serverOptions, locationConfigFile, locationOptions } from "./scope.js";

test("central sessions explicitly load private location configs without enabling project discovery", () => {
  const config = path.resolve("private/config/opencode");
  const engineer = path.resolve("factory-engineer/project/repository");
  const other = path.resolve("factory-engineer/other/repository");
  const options = locationOptions(config, engineer, false);
  assert.deepEqual(options, { project: false, system: false, claude: false,
    file: locationConfigFile(config, engineer) });
  assert.equal(path.dirname(options.file), path.join(config, "locations"));
  assert.notEqual(options.file, locationOptions(config, other, false).file);
  assert.notEqual(options.file, path.join(path.dirname(engineer), "opencode.json"));
  assert.deepEqual(locationOptions(config, engineer, true), { project: true, system: false, claude: true });
});

test("Windows location keys match Rust canonical device, drive and UNC paths", () => {
  const config = path.resolve("private/config");
  const expected = key => path.join(config, "locations", `${createHash("sha256").update(key).digest("hex")}.json`);
  assert.equal(locationConfigFile(config, String.raw`\\?\C:\Factory\repository`, "win32"), expected("c:/Factory/repository"));
  assert.equal(locationConfigFile(config, String.raw`C:\Factory\repository`, "win32"), expected("c:/Factory/repository"));
  assert.equal(locationConfigFile(config, String.raw`\\?\UNC\server\share\repository`, "win32"), expected("//server/share/repository"));
  assert.equal(locationConfigFile(config, "/factory/repository", "linux"), expected("/factory/repository"));
});

test("both runtimes retain the CLI database and use only the explicit private configuration", () => {
  const manifest = JSON.parse(readFileSync(new URL("./package.json", import.meta.url), "utf8"));
  const config = path.resolve("private/config/opencode");
  for (const repo of [true, false]) {
    const options = serverOptions({
      OPENCODE_PASSWORD: "fixture-password", OPENCODE_CONFIG_DIR: config,
      OPENCODE_CONFIG: "foreign.json", OPENCODE_CONFIG_CONTENT: '{"model":"foreign"}',
    }, repo);
    assert.deepEqual(options.database, { path: "opencode.db" });
    assert.deepEqual(options.config, { directory: config, project: repo });
    assert.equal(options.password, "fixture-password");
    assert.equal(options.app.channel, "latest");
    assert.equal(options.app.version, manifest.dependencies["@opencode/core"]);
  }
});

test("the boundary is the actual checkout/worktree, not the canonical main checkout", () => {
  const root = path.resolve("fixtures/worktree");
  const directory = path.join(root, "packages/web");
  assert.equal(discoveryRoot({
    directory, vcs: { type: "git" },
    project: { directory: root, canonical: path.resolve("fixtures/main") },
  }), root);
  assert.equal(discoveryRoot({ directory, project: { directory: path.parse(root).root } }), directory);
});

test("discovery is bounded to the current repo, not its parent or a sibling prefix", () => {
  const root = path.resolve("fixtures/repo");
  assert.equal(contains(root, root), true);
  assert.equal(contains(root, path.join(root, "packages/web")), true);
  assert.equal(contains(root, path.dirname(root)), false);
  assert.equal(contains(root, `${root}-other`), false);
  const calls = [];
  const fs = {
    up: (options) => { calls.push(options); return ["own config"]; },
    findUp: (...args) => { calls.push(args); return ["own instructions"]; },
    globUp: (...args) => { calls.push(args); return ["own glob"]; },
    readFileString: () => "tool access stays unchanged",
  };
  const bounded = scopedDiscovery(fs, root, () => []);
  const start = path.join(root, "packages/web");
  assert.deepEqual(bounded.up({ targets: ["."], start }), ["own config"]);
  assert.equal(calls.at(-1).stop, root);
  bounded.up({ targets: ["."], start, stop: path.dirname(root) });
  assert.equal(calls.at(-1).stop, root);
  bounded.findUp("AGENTS.md", start, path.parse(root).root);
  assert.equal(calls.at(-1)[2], root);
  bounded.globUp("*.md", start);
  assert.equal(calls.at(-1)[2], root);
  bounded.up({ targets: ["."], start, stop: path.join(root, "packages") });
  assert.equal(calls.at(-1).stop, path.join(root, "packages"));
  const count = calls.length;
  assert.deepEqual(bounded.up({ targets: ["."], start: path.dirname(root) }), []);
  assert.deepEqual(bounded.findUp("AGENTS.md", `${root}-other`), []);
  assert.deepEqual(bounded.globUp("*.md", path.dirname(root)), []);
  assert.equal(calls.length, count);
  assert.equal(bounded.readFileString(), "tool access stays unchanged");
});
