import path from "node:path";

// Bun 1.4.4's synchronous Glob scanner does not add the Windows long-path
// prefix itself, even though its module resolver supports those same paths.
// OpenCode discovers the host plugin modules synchronously during this call.
export function initializePluginRuntime(load, bun = globalThis.Bun, platform = process.platform) {
  if (platform !== "win32") return load();
  const prototype = bun.Glob.prototype;
  const scanSync = prototype.scanSync;
  prototype.scanSync = function(options) {
    const cwd = typeof options === "string" ? options : options?.cwd;
    if (typeof cwd !== "string") return scanSync.call(this, options);
    const namespaced = path.win32.toNamespacedPath(cwd);
    return scanSync.call(this, typeof options === "string" ? namespaced : { ...options, cwd: namespaced });
  };
  try {
    return load();
  } finally {
    prototype.scanSync = scanSync;
  }
}
