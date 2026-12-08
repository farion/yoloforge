// Entry: node src/main.ts --registration <file> --state <dir> [--port <n>] [--claude <path>]
// Drives the user's installed, unmodified Claude Code with the login made there (`claude auth login`).
import fs from "node:fs";
import path from "node:path";
import { randomBytes } from "node:crypto";
import { execFileSync } from "node:child_process";
import { parseArgs } from "node:util";
import { query } from "@anthropic-ai/claude-agent-sdk";
import { Sessions } from "./sessions.ts";
import { createServer, PROTOCOL } from "./server.ts";

const PASS_THROUGH = ["PATH", "HOME", "USER", "LOGNAME", "SHELL", "LANG", "LC_ALL", "TMPDIR", "TERM",
  "CLAUDE_CONFIG_DIR", "ANTHROPIC_API_KEY", "ANTHROPIC_BASE_URL",
  "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "AWS_REGION", "AWS_PROFILE", "CLOUD_ML_REGION", "ANTHROPIC_VERTEX_PROJECT_ID",
  "HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY", "NO_PROXY", "https_proxy", "http_proxy", "all_proxy", "no_proxy",
  "SSL_CERT_FILE", "SSL_CERT_DIR", "NODE_EXTRA_CA_CERTS", "LC_CTYPE", "LC_MESSAGES",
  "AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN", "AWS_CONFIG_FILE", "GOOGLE_APPLICATION_CREDENTIALS"];
const PASS_PREFIXES = ["CARGO_", "RUSTUP_", "XDG_"];

/** Explicit allow-list: Factory credentials and unrelated secrets never reach the agent. */
function childEnv(): Record<string, string> {
  const env: Record<string, string> = {};
  for (const [key, value] of Object.entries(process.env)) {
    if (value !== undefined && (PASS_THROUGH.includes(key) || PASS_PREFIXES.some((p) => key.startsWith(p)))) env[key] = value;
  }
  env.CLAUDE_AGENT_SDK_CLIENT_APP = "yoloforge-sidecar/1";
  env.GIT_TERMINAL_PROMPT = "0";
  return env;
}

function writeRegistration(file: string, data: object): void {
  const tmp = `${file}.${process.pid}.tmp`;
  fs.writeFileSync(tmp, JSON.stringify(data), { mode: 0o600 });
  fs.renameSync(tmp, file);
}

/** The installed CLI, never the SDK's bundled copy: the user's own login and updates apply. */
function installedClaude(explicit: string | undefined): string {
  const candidates = explicit ? [explicit] : (process.env.PATH ?? "").split(path.delimiter).filter(Boolean).map((dir) => path.join(dir, "claude"));
  for (const candidate of candidates) {
    try {
      fs.accessSync(candidate, fs.constants.X_OK);
      if (!fs.statSync(candidate).isFile()) continue;
      return path.resolve(candidate); // stays valid across Claude Code auto-updates, unlike its versioned target
    } catch {
      continue;
    }
  }
  console.error("Claude Code nicht gefunden. Installieren (https://code.claude.com), mit `claude auth login` anmelden oder --claude <pfad> angeben.");
  process.exit(2);
}

function packageVersion(url: URL): string {
  return (JSON.parse(fs.readFileSync(url, "utf8")) as { version: string }).version;
}

const { values } = parseArgs({ options: {
  registration: { type: "string" }, state: { type: "string" }, port: { type: "string", default: "0" }, claude: { type: "string" },
  "exit-on-stdin-eof": { type: "boolean", default: false },
} });
if (!values.registration || !values.state) {
  console.error("Aufruf: node src/main.ts --registration <datei> --state <ordner> [--port <n>] [--claude <pfad>]");
  process.exit(2);
}
const stateDir = path.resolve(values.state);
const token = randomBytes(32).toString("base64url");
const claude = installedClaude(values.claude ?? process.env.FACTORY_CLAUDE_BIN);
if (process.env.ANTHROPIC_API_KEY) console.error("agent-backend: ANTHROPIC_API_KEY ist gesetzt; Claude Code rechnet über die API ab, nicht über das Abo.");
const claudeVersion = execFileSync(claude, ["--version"], { encoding: "utf8", timeout: 15000 }).trim().split(" ")[0];
const sessions = new Sessions(stateDir, query, childEnv(), claude);
const sdkVersion = packageVersion(new URL("../node_modules/@anthropic-ai/claude-agent-sdk/package.json", import.meta.url));
const server = createServer(sessions, token, {
  backend: "claude-code", version: packageVersion(new URL("../package.json", import.meta.url)) ?? "0", sdk_version: sdkVersion, claude_version: claudeVersion,
  capabilities: ["session_archive", "session_lifecycle"],
});
server.listen(Number(values.port), "127.0.0.1", () => {
  const port = (server.address() as { port: number }).port;
  writeRegistration(path.resolve(values.registration as string),
    { url: `http://127.0.0.1:${port}/`, token, protocol: PROTOCOL, pid: process.pid });
  console.error(`agent-backend ${PROTOCOL} bereit auf 127.0.0.1:${port} (Claude Code ${claudeVersion}, ${claude})`);
});
const shutdown = () => {
  server.close(() => process.exit(0));
  server.closeAllConnections();
};
for (const signal of ["SIGTERM", "SIGINT"] as const) process.on(signal, shutdown);
// The Runner holds our stdin open; EOF means it died without signalling, so no agent keeps running unsupervised.
if (values["exit-on-stdin-eof"]) process.stdin.on("end", shutdown).resume();
