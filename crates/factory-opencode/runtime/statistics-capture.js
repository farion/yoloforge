// Operation-boundary measurements, not backups or VCS snapshots. Nothing is
// written into the checkout. Contents survive only for changed files, in the
// native durable event that already records the operation's outcome.
import { readdir, lstat, readFile, realpath } from "node:fs/promises";
import path from "node:path";

const MAX_FILE = 8 * 1024 * 1024;
const MAX_CONTENT = 64 * 1024 * 1024;
let sequence = 0;
const boundary = () => sequence = Math.max(sequence + 1, Date.now() * 1000);
export const portablePath = (relative, platform = process.platform) =>
  platform === "win32" ? relative.replaceAll("\\","/") : relative;

export async function scanFiles(root, previous = new Map(), paths) {
  const files = new Map();
  const unknown = new Map(), prefixes = new Set();
  let bytes = 0, missing = false;
  // Compare canonical paths on both sides of the checkout boundary. Windows
  // temporary directories can contain short-name aliases; assigned checkouts
  // can also be reached through a symlink or junction.
  try { root = await realpath(root); }
  catch (error) {
    if (error.code !== "ENOENT") { missing = true; prefixes.add(""); }
    return { files, missing, unknown, prefixes };
  }
  async function file(relative) {
    relative = portablePath(relative);
    const absolute = path.resolve(root, relative);
    if (path.relative(root, absolute).split(path.sep).includes("..")) { missing = true; return; }
    try {
      const stat = await lstat(absolute);
      // Do not traverse symlinks out of a session's assigned checkout.
      if (!stat.isFile()) {
        if (previous.has(relative) || stat.isSymbolicLink()) {missing=true;unknown.set(relative,"non-regular");}
        return;
      }
      const actual = await realpath(absolute);
      const relativeActual = path.relative(root, actual);
      if (path.isAbsolute(relativeActual) || relativeActual === ".." || relativeActual.startsWith(`..${path.sep}`)) {
        missing = true;unknown.set(relative,"outside-checkout");return;
      }
      const signature = `${stat.dev}:${stat.ino}:${stat.size}:${stat.mtimeMs}:${stat.ctimeMs}`;
      if (stat.size > MAX_FILE || bytes + stat.size > MAX_CONTENT) {
        missing = true;unknown.set(relative,signature);return;
      }
      bytes += stat.size;
      const old = previous.get(relative);
      const content = old?.signature === signature ? old.content : await readFile(absolute);
      files.set(relative, { signature, content });
    } catch (error) {
      if (error.code !== "ENOENT") {missing = true;unknown.set(relative,"unreadable");}
    }
  }
  async function walk(directory) {
    try {
      for (const entry of await readdir(path.join(root, directory), { withFileTypes: true })) {
        // The VCS object database is never project editing volume.
        if (entry.name === ".git") continue;
        const relative = directory ? `${directory}/${entry.name}` : entry.name;
        if (entry.isDirectory()) await walk(relative);
        else if (entry.isFile()) await file(relative);
      }
    } catch (error) {
      if (error.code !== "ENOENT") {missing = true;prefixes.add(directory);}
    }
  }
  if (paths) for (const relative of paths) await file(relative);
  else await walk("");
  return { files, missing, unknown, prefixes };
}

export function changedFiles(before, after) {
  const files = [];
  let size = 0, missing = before.missing || after.missing;
  const unavailable = (scan,name) => scan.unknown?.has(name) ||
    [...scan.prefixes ?? []].some(prefix=>!prefix || name===prefix || name.startsWith(`${prefix}/`)) ||
    scan.missing && !scan.unknown && !scan.prefixes;
  for (const name of new Set([...before.files.keys(), ...after.files.keys(),
      ...before.unknown?.keys() ?? [],...after.unknown?.keys() ?? []])) {
    if (files.length >= 256 || size + Buffer.byteLength(name) + 128 > 1024 * 1024) {missing=true;continue;}
    if (unavailable(before,name) || unavailable(after,name)) {
      if (before.unknown?.has(name) && before.unknown.get(name)===after.unknown?.get(name)) continue;
      files.push({path:name,before:"",after:"",before_exists:before.files.has(name)||Boolean(before.unknown?.has(name)),
        after_exists:after.files.has(name)||Boolean(after.unknown?.has(name)),complete:false});
      size+=Buffer.byteLength(name)+128;missing=true;
      continue;
    }
    const a = before.files.get(name)?.content ?? Buffer.alloc(0);
    const b = after.files.get(name)?.content ?? Buffer.alloc(0);
    if (a.equals(b) && before.files.has(name) === after.files.has(name)) continue;
    // Keep an individual native event below the existing archive page budget.
    // An overflow is an explicit coverage gap, never a measured zero.
    if (size + a.length + b.length + Buffer.byteLength(name) + 128 > 1024 * 1024) {
      missing = true;
      files.push({path:name,before:"",after:"",before_exists:before.files.has(name),
        after_exists:after.files.has(name),complete:false});
      continue;
    }
    size += a.length + b.length + Buffer.byteLength(name) + 128;
    files.push({ path: name, before: a.toString("hex"), after: b.toString("hex"),
      before_exists:before.files.has(name),after_exists:after.files.has(name) });
  }
  return { files, missing, order:boundary() };
}

// Measurements in one checkout share a boundary. Parallel/nested tool
// completions must not publish the same physical change twice.
export class FileCapture {
  roots = new Map();
  async begin(root, listPaths, owner = "", emit) {
    let state = this.roots.get(root);
    if (!state) {
      state = { active: 0, clients:0, last: undefined, pending: Promise.resolve(), owners:new Set(), ambiguous:false,operations:new Set() };
      this.roots.set(root, state);
    }
    state.clients++;
    const operation={emit,parts:[]};
    const scan = async () => {
      const paths = listPaths ? await listPaths() : undefined;
      return scanFiles(root,state.last?.files,paths ? new Set([...paths.map(name=>portablePath(name)),
        ...state.last?.files.keys() ?? [],...state.last?.unknown?.keys() ?? []]) : undefined);
    };
    const enter = state.pending.then(async () => {
      const current = await scan();
      if (state.active === 0) {
        state.last = current;state.owners.clear();state.ambiguous = false;
      } else {
        // A Code Mode program can write directly before invoking a nested
        // tool. Seal that outer edit before the nested tool can undo it.
        const change=state.ambiguous ? {files:[],missing:true} : changedFiles(state.last,current);
        const outer=state.operations.values().next().value;
        if (outer && (change.files.length || change.missing)) {
          if (outer.emit) await outer.emit(change);else outer.parts.push(change);
        }
        state.last=current;
      }
      state.owners.add(owner);
      if (state.owners.size > 1) state.ambiguous = true;
      state.active++;
      state.operations.add(operation);
    });
    state.pending = enter.catch(() => {});
    try { await enter; } catch (error) {
      state.clients--;
      if (state.clients === 0) this.roots.delete(root);
      throw error;
    }
    return async () => {
      const leave = state.pending.then(async () => {
        try {
          const current = await scan();
          const change = state.ambiguous ? {files:[],missing:true} : changedFiles(state.last, current);
          if (operation.emit) await operation.emit(change);
          state.last = current;
          return operation.parts.length ? {...change,
            files:[...operation.parts.flatMap(part=>part.files),...change.files],
            missing:change.missing || operation.parts.some(part=>part.missing)} : change;
        } catch (error) {
          if (state.last) state.last.missing = true;
          throw error;
        } finally {
          state.active--;state.clients--;state.operations.delete(operation);
          if (state.clients === 0) this.roots.delete(root);
        }
      });
      state.pending = leave.catch(() => {});
      return leave;
    };
  }
}
