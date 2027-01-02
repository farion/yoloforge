import { Plugin } from "@opencode/plugin"
import { createHash } from "node:crypto"
import { mkdir, open, readFile, realpath, writeFile } from "node:fs/promises"
import path from "node:path"
import { fileURLToPath } from "node:url"

const digest = value => createHash("sha256").update(value).digest("hex")
const registry = fileURLToPath(new URL("./worktrees/", import.meta.url))

export default Plugin.define({
  id: "yoloforge.build-cache",
  async setup(ctx) {
    await ctx.shell.hook("create.before", async ({ cwd, env }) => {
      const workspace = await realpath(ctx.location.directory).catch(() => undefined)
      const directory = await realpath(cwd).catch(() => undefined)
      if (!workspace || !directory) return
      const relative = path.relative(workspace, directory)
      if (path.isAbsolute(relative) || relative === ".." || relative.startsWith(`..${path.sep}`)) return
      const workspaceKey = process.platform === "win32" ? workspace.replaceAll("\\", "/") : workspace
      const entry = await readFile(path.join(registry, `${digest(workspaceKey)}.json`), "utf8")
        .catch(error => { if (error.code !== "ENOENT") throw error })
      if (!entry) return
      const { cache, worktree, scratch } = JSON.parse(entry)
      if (worktree !== workspaceKey || !path.isAbsolute(cache)) return
      if (scratch && path.resolve(scratch) === path.join(path.dirname(workspace), ".intent-tmp", path.basename(workspace))) {
        env.TEMP = env.TMP = env.TMPDIR = path.resolve(scratch)
      }

      // Only npm's download cache is shared: npm still installs node_modules in the worktree.
      const npm = path.join(cache, "npm")
      await mkdir(npm, { recursive: true })
      env.npm_config_cache = npm

      // Isolate checkouts, not lockfile/toolchain revisions: Cargo already
      // invalidates those. Extra generations used to accumulate indefinitely.
      const key = digest(`${process.platform}\0${process.arch}\0${workspaceKey}`).slice(0, 32)
      const cargo = path.join(cache, "c", key)
      await mkdir(cargo, { recursive: true })
      await writeFile(path.join(cargo, ".worktree"), workspaceKey)
      const used = await open(path.join(cargo, ".last-used"), "a")
      try {
        const now = new Date()
        await used.utimes(now, now)
      } finally {
        await used.close()
      }
      env.CARGO_TARGET_DIR = cargo
    })
  },
})
