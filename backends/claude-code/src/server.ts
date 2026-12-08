// agent-backend-v1 over HTTP on 127.0.0.1 only. See docs/agent-backends.md §4.
import http from "node:http";
import { timingSafeEqual } from "node:crypto";
import { HttpError, type Sessions } from "./sessions.ts";
import { ReplyError, type Kind } from "./requests.ts";

export const PROTOCOL = "agent-backend-v1";
const BODY_LIMIT = 8 * 1024 * 1024;

export type Info = { backend: string; version: string; sdk_version: string; claude_version?: string; capabilities: string[] };

function authorized(header: string | undefined, token: string): boolean {
  const expected = Buffer.from(`Bearer ${token}`);
  const actual = Buffer.from(header ?? "");
  return actual.length === expected.length && timingSafeEqual(actual, expected);
}

async function readJson(req: http.IncomingMessage): Promise<Record<string, unknown>> {
  const chunks: Buffer[] = [];
  let size = 0;
  for await (const chunk of req) {
    size += (chunk as Buffer).length;
    if (size > BODY_LIMIT) throw new HttpError(413, "Body zu groß");
    chunks.push(chunk as Buffer);
  }
  if (size === 0) return {};
  let value: unknown;
  try {
    value = JSON.parse(Buffer.concat(chunks).toString("utf8"));
  } catch {
    throw new HttpError(400, "Ungültiges JSON");
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) throw new HttpError(400, "JSON-Objekt erwartet");
  return value as Record<string, unknown>;
}

function send(res: http.ServerResponse, status: number, body: unknown): void {
  res.writeHead(status, { "content-type": "application/json", "cache-control": "no-store" });
  res.end(JSON.stringify(body));
}

type Route = (match: RegExpExecArray, url: URL, req: http.IncomingMessage) => Promise<unknown> | unknown;

export function createServer(sessions: Sessions, token: string, info: Info): http.Server {
  const routes: [string, RegExp, Route][] = [
    ["GET", /^\/v1\/info$/, () => ({ protocol: PROTOCOL, ...info })],
    ["GET", /^\/v1\/active$/, () => ({ data: sessions.activeSessions() })],
    ["POST", /^\/v1\/sessions$/, async (_m, _u, req) => ({ data: { id: sessions.create(await readJson(req)) } })],
    ["GET", /^\/v1\/sessions\/([^/]+)$/, (m) => found(sessions.session(m[1]))],
    ["POST", /^\/v1\/sessions\/([^/]+)\/prompts$/, async (m, _u, req) => ({ data: sessions.prompt(m[1], await readJson(req)) })],
    ["GET", /^\/v1\/sessions\/([^/]+)\/inbox$/, (m) => ({ data: sessions.inbox(m[1]) })],
    ["GET", /^\/v1\/sessions\/([^/]+)\/messages$/, (m, u) => sessions.messages(m[1], u.searchParams)],
    ["GET", /^\/v1\/sessions\/([^/]+)\/messages\/([^/]+)$/, (m) => found(sessions.message(m[1], m[2]))],
    ["GET", /^\/v1\/sessions\/([^/]+)\/requests$/, (m, u) => {
      sessions.require(m[1]);
      return { data: sessions.requests.list(m[1], kindOf(u.searchParams.get("kind"))) };
    }],
    ["GET", /^\/v1\/sessions\/([^/]+)\/requests\/([^/]+)$/, (m) => { sessions.require(m[1]); return found(sessions.requests.detail(m[1], m[2])); }],
    ["POST", /^\/v1\/sessions\/([^/]+)\/requests\/([^/]+)\/reply$/, async (m, _u, req) => {
      sessions.require(m[1]);
      const body = await readJson(req);
      try {
        if (!sessions.requests.reply(m[1], m[2], body)) throw new HttpError(404, "Anfrage unbekannt oder bereits beantwortet");
      } catch (error) {
        if (error instanceof ReplyError) throw new HttpError(400, error.message);
        throw error;
      }
      return { data: { id: m[2] } };
    }],
    ["DELETE", /^\/v1\/sessions\/([^/]+)$/, async (m) => { await sessions.delete(m[1]); return { data: true }; }],
    ["POST", /^\/v1\/sessions\/([^/]+)\/archive$/, async (m, _u, req) => ({ data: sessions.archive(m[1], (await readJson(req)).archived) })],
    ["POST", /^\/v1\/sessions\/([^/]+)\/interrupt$/, async (m) => { await sessions.interrupt(m[1]); return { data: true }; }],
  ];
  return http.createServer(async (req, res) => {
    try {
      const port = (req.socket.address() as { port: number }).port;
      if (req.headers.host !== `127.0.0.1:${port}`) throw new HttpError(403, "Host nicht erlaubt");
      if (!authorized(req.headers.authorization, token)) throw new HttpError(401, "Token ungültig");
      if (req.headers["x-agent-backend-protocol"] !== "1") throw new HttpError(400, "x-agent-backend-protocol: 1 erforderlich");
      const url = new URL(req.url ?? "/", "http://127.0.0.1");
      for (const [method, pattern, handler] of routes) {
        const match = pattern.exec(url.pathname);
        if (match && req.method === method) return send(res, 200, await handler(match, url, req));
      }
      throw new HttpError(404, "Route unbekannt");
    } catch (error) {
      const status = error instanceof HttpError ? error.status : 500;
      const message = error instanceof Error ? error.message : String(error);
      if (status === 500) console.error(`agent-backend: ${message}`);
      send(res, status, { code: status, message });
    }
  });
}

function found(value: unknown): unknown {
  if (value === null) throw new HttpError(404, "Nicht vorhanden");
  return { data: value };
}

function kindOf(value: string | null): Kind {
  if (value === "permission" || value === "form") return value;
  throw new HttpError(400, "kind muss permission oder form sein");
}
