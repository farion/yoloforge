import assert from "node:assert/strict"
import { execFileSync } from "node:child_process"
import { createHash } from "node:crypto"
import { mkdtemp, mkdir, readFile, realpath, rm, stat, utimes, writeFile } from "node:fs/promises"
import os from "node:os"
import path from "node:path"
import { pathToFileURL } from "node:url"
import { test } from "node:test"

test("shell reuses compatible cache paths without exposing them to other projects or checkouts", async t => {
  const tmp = await realpath(await mkdtemp(path.join(os.tmpdir(), "factory-build-cache-")))
  t.after(() => rm(tmp, { recursive: true, force: true }))
  const plugin = path.join(tmp, "index.mjs")
  const script = await readFile(new URL("../src/build_cache.js", import.meta.url), "utf8")
  await writeFile(plugin, script.replace('import { Plugin } from "@opencode/plugin"', "const Plugin = { define: value => value }"))
  const { default: { setup } } = await import(pathToFileURL(plugin))
  const registry = path.join(tmp, "worktrees")
  await mkdir(registry)
  const register = async (name, project, runner) => {
    const directory = path.join(tmp, name)
    const cache = path.join(tmp, "persistent", runner, project)
    await mkdir(directory)
    const worktree = process.platform === "win32" ? directory.replaceAll("\\", "/") : directory
    const key = createHash("sha256").update(worktree).digest("hex")
    const scratch = path.join(tmp, ".intent-tmp", name)
    await mkdir(scratch, { recursive: true })
    await writeFile(path.join(registry, `${key}.json`), JSON.stringify({ worktree, cache, scratch }))
    return directory
  }
  const run = async (directory, cwd = directory) => {
    let hook
    await setup({ location: { directory }, shell: { hook: (name, fn) => { assert.equal(name, "create.before"); hook = fn } } })
    const env = {}
    await hook({ cwd, env })
    return env
  }
  const a = await register("intent-a", "project-a", "runner-a")
  const b = await register("intent-b", "project-a", "runner-a")
  const c = await register("intent-c", "project-b", "runner-a")
  const d = await register("intent-d", "project-a", "runner-b")
  const first = await run(a)
  assert.match(path.basename(first.CARGO_TARGET_DIR), /^[a-f0-9]{32}$/)
  for (const key of ["TEMP", "TMP", "TMPDIR"]) {
    assert.equal(first[key], path.join(tmp, ".intent-tmp", "intent-a"))
  }
  assert.deepEqual(await run(a), first)
  const second = await run(b)
  assert.notEqual(first.TEMP, second.TEMP)
  assert.notEqual(second.CARGO_TARGET_DIR, first.CARGO_TARGET_DIR)
  assert.equal(second.npm_config_cache, first.npm_config_cache)
  const usage = path.join(second.CARGO_TARGET_DIR, ".last-used")
  await utimes(usage, new Date("2000-01-01"), new Date("2000-01-01"))
  await run(b)
  assert.ok((await stat(usage)).mtimeMs > Date.parse("2000-01-02"))
  for (const dir of [c, d]) {
    const other = await run(dir)
    assert.notEqual(other.CARGO_TARGET_DIR, first.CARGO_TARGET_DIR)
    assert.notEqual(other.npm_config_cache, first.npm_config_cache)
  }
  await writeFile(path.join(b, "rust-toolchain.toml"), '[toolchain]\nchannel="stable"\n')
  const changed = await run(b)
  assert.equal(changed.CARGO_TARGET_DIR, second.CARGO_TARGET_DIR)
  assert.equal(changed.npm_config_cache, first.npm_config_cache)
  await writeFile(path.join(b, "Cargo.lock"), "changed dependency graph")
  assert.equal((await run(b)).CARGO_TARGET_DIR, second.CARGO_TARGET_DIR)
  assert.equal(await readFile(path.join(second.CARGO_TARGET_DIR, ".worktree"), "utf8"),
    process.platform === "win32" ? b.replaceAll("\\", "/") : b)
  assert.deepEqual(await run(a, b), {})
  assert.deepEqual(await run(tmp), {})

  if (process.env.FACTORY_CACHE_REAL_TOOLS === "1") {
    const exec = (command, args, cwd, env = {}) => {
      // On Windows npm is a .cmd shim, not an executable for execFileSync.
      if (process.platform === "win32" && command === "npm") {
        command = process.execPath
        args = [path.join(path.dirname(command), "node_modules/npm/bin/npm-cli.js"), ...args]
      }
      return execFileSync(command, args, {
        cwd, env: { ...process.env, ...env }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"],
      }).trim()
    }
    // Both worktrees get the same lockfile but different Cargo output paths:
    // without worktree isolation the second run can execute the first binary.
    await rm(path.join(b, "rust-toolchain.toml"))
    await rm(path.join(b, "Cargo.lock"))
    for (const [dir, value] of [[a, "first"], [b, "second"], [c, "other-project"]]) {
      await mkdir(path.join(dir, "src"))
      await writeFile(path.join(dir, "Cargo.toml"), '[package]\nname="cache_probe"\nversion="0.1.0"\nedition="2021"\n')
      await writeFile(path.join(dir, "src", "main.rs"), `fn main() { println!("${value}"); }\n`)
      exec("cargo", ["generate-lockfile", "--offline"], dir)
    }
    const aEnv = await run(a)
    assert.notEqual((await run(b)).CARGO_TARGET_DIR, aEnv.CARGO_TARGET_DIR)
    for (const [dir, value] of [[a, "first"], [b, "second"], [a, "first"], [c, "other-project"]]) {
      const env = await run(dir)
      assert.equal(exec("cargo", ["run", "--offline", "--quiet"], dir, env), value)
    }
    // Reusing a worktree's stable target must still rebuild changed sources.
    await writeFile(path.join(a, "src", "main.rs"), 'fn main() { println!("updated"); }\n')
    assert.equal(exec("cargo", ["run", "--offline", "--quiet"], a, await run(a)), "updated")

    const packageDir = path.join(tmp, "package")
    await mkdir(packageDir)
    await writeFile(path.join(packageDir, "package.json"), '{"name":"factory-cache-probe","version":"1.0.0"}')
    const tarball = path.join(packageDir, exec("npm", ["pack", "--offline", "--ignore-scripts", "--silent"], packageDir, aEnv))
    const cacheDir = (env, dir) => exec("npm", ["config", "get", "cache"], dir, env)
    assert.equal(cacheDir(aEnv, a), cacheDir(await run(b), b))
    assert.notEqual(cacheDir(aEnv, a), cacheDir(await run(c), c))
    for (const dir of [a, b]) {
      const env = await run(dir)
      exec("npm", ["install", "--offline", "--ignore-scripts", "--no-audit", "--no-fund", "--no-package-lock", tarball], dir, env)
      const installed = path.join(dir, "node_modules/factory-cache-probe/package.json")
      assert.equal(JSON.parse(await readFile(installed, "utf8")).name, "factory-cache-probe")
      assert.equal(await realpath(installed), installed)
    }
    assert.match(exec("npm", ["cache", "ls"], b, await run(b)), /factory-cache-probe/)
  }
})
