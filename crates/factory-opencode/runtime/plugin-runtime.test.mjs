import assert from "node:assert/strict";
import { test } from "node:test";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { initializePluginRuntime } from "./plugin-runtime.js";

test("Windows plugin discovery preserves scan options and restores the scanner after failure", () => {
  const calls = [];
  class Glob {
    scanSync(options) { calls.push([this, options]); return ["index.js"]; }
  }
  const original = Glob.prototype.scanSync;
  const glob = new Glob();
  const cwd = `C:\\private\\${"runtime-".repeat(40)}\\dist`;
  const options = { cwd, dot: true, onlyFiles: true };
  const failure = new Error("module load failed");
  assert.throws(() => initializePluginRuntime(() => {
    assert.deepEqual([...glob.scanSync(options)], ["index.js"]);
    glob.scanSync(cwd);
    glob.scanSync();
    throw failure;
  }, { Glob }, "win32"), error => error === failure);
  assert.equal(Glob.prototype.scanSync, original);
  assert.deepEqual(calls, [
    [glob, { ...options, cwd: path.win32.toNamespacedPath(cwd) }],
    [glob, path.win32.toNamespacedPath(cwd)],
    [glob, undefined],
  ]);
  assert.equal(options.cwd, cwd);
  assert.equal(initializePluginRuntime(() => 42, { Glob }, "win32"), 42);
  assert.equal(Glob.prototype.scanSync, original);
  assert.equal(initializePluginRuntime(() => 43, undefined, "linux"), 43);
});

test("Bun plugin discovery scans real Windows paths beyond MAX_PATH", {
  skip: process.platform !== "win32" || !globalThis.Bun,
}, () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "yoloforge-plugin-runtime-"));
  const directory = path.join(root, "isolated-server-" + "a".repeat(64),
    "nested-".repeat(15), "node_modules", "@opencode", "plugin", "dist");
  const namespaced = path.toNamespacedPath(directory);
  const original = Bun.Glob.prototype.scanSync;
  try {
    assert.ok(directory.length > 260);
    fs.mkdirSync(namespaced, { recursive: true });
    fs.writeFileSync(path.join(namespaced, "index.js"), "export {};\n");
    const files = initializePluginRuntime(() => [...new Bun.Glob("**/*.js").scanSync({ cwd: directory })]);
    assert.deepEqual(files, ["index.js"]);
    assert.equal(Bun.Glob.prototype.scanSync, original);
  } finally {
    fs.rmSync(path.toNamespacedPath(root), { recursive: true, force: true });
  }
});
