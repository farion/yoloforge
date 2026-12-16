import assert from "node:assert/strict";
import { test } from "node:test";
import path from "node:path";
import { contains, discoveryRoot, scopedDiscovery, serverOptions } from "./scope.js";

test("both runtimes retain the CLI database and use only the explicit private configuration", () => {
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
