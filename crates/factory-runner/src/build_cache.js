import { Plugin } from "@opencode/plugin"
import { createHash } from "node:crypto"
import { mkdir, readFile, realpath } from "node:fs/promises"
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
      const { cache, worktree } = JSON.parse(entry)
      if (worktree !== workspaceKey || !path.isAbsolute(cache)) return

      // Only npm's download cache is shared: npm still installs node_modules in the worktree.
      const npm = path.join(cache, "npm")
      await mkdir(npm, { recursive: true })
      env.npm_config_cache = npm

      // Cargo can treat another checkout of the same package as fresh even
      // when its sources differ. Keep build artifacts scoped to the worktree;
      // Cargo still checks compiler, flags, target and profile changes there.
      const key = createHash("sha256").update(`${process.platform}\0${process.arch}\0${workspaceKey}`)
      for (const name of ["Cargo.lock", "rust-toolchain", "rust-toolchain.toml"]) {
        const content = await readFile(path.join(workspace, name))
          .catch(error => { if (error.code !== "ENOENT") throw error; return Buffer.alloc(0) })
        key.update(`\0${name}\0${digest(content)}`)
      }
      const cargo = path.join(cache, "c", key.digest("hex").slice(0, 32))
      await mkdir(cargo, { recursive: true })
      env.CARGO_TARGET_DIR = cargo
    })
  },
})
