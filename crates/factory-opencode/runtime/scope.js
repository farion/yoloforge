import path from "node:path";
import { createHash } from "node:crypto";

// Paths are resolved through the native filesystem before entering this helper.
// Only Factory-written documents in the private configuration tree are loaded.
export function locationConfigFile(configDirectory, directory, platform = process.platform) {
  if (platform === "win32") {
    directory = directory.replace(/^\\\\\?\\UNC\\/u, "//").replace(/^\\\\\?\\/u, "").replaceAll("\\", "/");
    directory = directory.replace(/^[A-Z]:/u, drive => drive.toLowerCase());
  }
  const key = createHash("sha256").update(directory).digest("hex");
  return path.join(configDirectory, "locations", `${key}.json`);
}

export function locationOptions(configDirectory, directory, repo) {
  return { project: repo, system: false, claude: repo,
    ...!repo && { file: locationConfigFile(configDirectory, directory) } };
}

/** @param {import("@opencode/core/location").Location.Interface} location */
export function discoveryRoot(location) {
  return location.vcs ? location.project.directory : location.directory;
}

/**
 * @param {{OPENCODE_PASSWORD?: string, OPENCODE_CONFIG_DIR?: string}} environment
 * @param {boolean} repo
 * @returns {import("@opencode/server/options").ServerOptions}
 */
export function serverOptions(environment, repo) {
  return {
    app: { name: "cli", version: "2.4.1", channel: "latest" },
    password: environment.OPENCODE_PASSWORD,
    // The SDK defaults to :memory:. Preserve the CLI's durable database,
    // relative to our private Global.data (XDG_DATA_HOME/opencode).
    database: { path: "opencode.db" },
    config: { directory: environment.OPENCODE_CONFIG_DIR, project: repo },
  };
}

export function contains(root, candidate) {
  const relative = path.relative(root, candidate);
  return relative === "" || (!path.isAbsolute(relative) && relative !== ".." && !relative.startsWith(`..${path.sep}`));
}

// Decorate only the filesystem used by OpenCode's configuration/instruction
// discovery. Agent tools retain their normal filesystem and process access.
/**
 * @param {import("@opencode/util/fs-util").FSUtil.Interface} fs
 * @param {string} root
 * @param {() => import("effect").Effect.Effect<string[]>} empty
 * @returns {import("@opencode/util/fs-util").FSUtil.Interface}
 */
export function scopedDiscovery(fs, root, empty) {
  const stop = (start, requested) => {
    if (!contains(root, start)) return undefined;
    return requested && contains(root, requested) && contains(requested, start) ? requested : root;
  };
  return {
    ...fs,
    up(options) {
      const boundary = stop(options.start, options.stop);
      return boundary === undefined ? empty() : fs.up({ ...options, stop: boundary });
    },
    findUp(target, start, requested) {
      const boundary = stop(start, requested);
      return boundary === undefined ? empty() : fs.findUp(target, start, boundary);
    },
    globUp(pattern, start, requested) {
      const boundary = stop(start, requested);
      return boundary === undefined ? empty() : fs.globUp(pattern, start, boundary);
    },
  };
}
