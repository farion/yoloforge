// Entry: node src/main.ts --registration <file> --state <dir> [--port <n>] [--claude <path>]
import fs from "node:fs";
import path from "node:path";
import { randomBytes } from "node:crypto";
import { parseArgs } from "node:util";
import { query } from "@anthropic-ai/claude-agent-sdk";
import { Sessions } from "./sessions.ts";
import { createServer, PROTOCOL } from "./server.ts";

const PASS_THROUGH = ["PATH", "HOME", "USER", "LOGNAME", "SHELL", "LANG", "LC_ALL", "TMPDIR", "TERM",
  "ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN", "ANTHROPIC_BASE_URL",
  "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "AWS_REGION", "AWS_PROFILE", "CLOUD_ML_REGION", "ANTHROPIC_VERTEX_PROJECT_ID",
  "HTTPS_PROXY", "NO_PROXY", "SSL_CERT_FILE", "NODE_EXTRA_CA_CERTS"];
const PASS_PREFIXES = ["CARGO_", "RUSTUP_"];

/** Explicit allow-list: Factory credentials and unrelated secrets never reach the agent. */
function childEnv(stateDir: string): Record<string, string> {
  const env: Record<string, string> = {};
  for (const [key, value] of Object.entries(process.env)) {
    if (value !== undefined && (PASS_THROUGH.includes(key) || PASS_PREFIXES.some((p) => key.startsWith(p)))) env[key] = value;
  }
  env.CLAUDE_CONFIG_DIR = path.join(stateDir, "claude");
  env.CLAUDE_AGENT_SDK_CLIENT_APP = "yoloforge-sidecar/1";
  env.GIT_TERMINAL_PROMPT = "0";
  return env;
}

function writeRegistration(file: string, data: object): void {
  const tmp = `${file}.${process.pid}.tmp`;
  fs.writeFileSync(tmp, JSON.stringify(data), { mode: 0o600 });
  fs.renameSync(tmp, file);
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
fs.mkdirSync(path.join(stateDir, "claude"), { recursive: true, mode: 0o700 });
const token = randomBytes(32).toString("base64url");
const env = childEnv(stateDir);
// In-process SDK helpers such as deleteSession resolve transcripts through this variable.
process.env.CLAUDE_CONFIG_DIR = env.CLAUDE_CONFIG_DIR;
const sessions = new Sessions(stateDir, query, env, values.claude);
const sdkVersion = packageVersion(new URL("../node_modules/@anthropic-ai/claude-agent-sdk/package.json", import.meta.url));
const server = createServer(sessions, token, {
  backend: "claude-code", version: packageVersion(new URL("../package.json", import.meta.url)) ?? "0", sdk_version: sdkVersion,
  capabilities: ["session_archive", "session_lifecycle"],
});
server.listen(Number(values.port), "127.0.0.1", () => {
  const port = (server.address() as { port: number }).port;
  writeRegistration(path.resolve(values.registration as string),
    { url: `http://127.0.0.1:${port}/`, token, protocol: PROTOCOL, pid: process.pid });
  console.error(`agent-backend ${PROTOCOL} bereit auf 127.0.0.1:${port}`);
});
const shutdown = () => {
  server.close(() => process.exit(0));
  server.closeAllConnections();
};
for (const signal of ["SIGTERM", "SIGINT"] as const) process.on(signal, shutdown);
// The Runner holds our stdin open; EOF means it died without signalling, so no agent keeps running unsupervised.
if (values["exit-on-stdin-eof"]) process.stdin.on("end", shutdown).resume();
