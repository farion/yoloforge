# Claude-Code-Sidecar (`agent-backend-v1`)

Separater Prozess, der das Claude Agent SDK hostet und für den YoloForge-Runner
das Protokoll `agent-backend-v1` bereitstellt (Entwurf und Abbildung:
[docs/agent-backends.md](../../docs/agent-backends.md)). Der Runner startet und
überwacht ihn selbst (siehe „Betrieb mit dem Runner“).

**Lizenzhinweis:** Dieser Ordner steht unter GPLv3. Das npm-Paket
`@anthropic-ai/claude-agent-sdk` ist **nicht** Teil des Repositorys, sondern
proprietär („© Anthropic PBC. All rights reserved", Anthropic Commercial Terms
of Service) und bringt ein natives Claude-Code-Binary mit. Es wird bei der
Installation von npm geladen. Vor jeder Weitergabe von Paketen, die das SDK
enthalten, die Lizenzlage klären.

## Voraussetzungen

- Node.js ≥ 22.18 (TypeScript wird per Type-Stripping direkt ausgeführt;
  entwickelt und getestet mit Node 26.14). Kein Build-Schritt.
- Git im `PATH` (Ermittlung des Stream-Branches).
- Zugang zu Claude: API-Schlüssel oder Claude-Anmeldung (siehe unten).

## Installation

```sh
cd backends/claude-code
npm ci          # exakt gepinnte Versionen aus package-lock.json
npm run check   # Typprüfung (tsc --noEmit)
npm test        # schnelle Tests ohne Modell und ohne Netz
# Rust-Client gegen echten Sidecar mit Mock-Modell (aus dem Repository-Wurzelordner):
# cargo test -p factory-agent-backend --test claude_code_smoke
```

`npm ci` installiert nur das Binary der eigenen Plattform. Für Container das
Image auf derselben Plattform bauen, auf der es läuft.

## Authentifizierung

Der Sidecar gibt dem Claude-Code-Prozess eine **explizit gefilterte Umgebung**
weiter (keine Factory-Tokens). Übernommen werden u. a. `PATH`, `HOME`, `LANG`,
`ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `CLAUDE_CODE_OAUTH_TOKEN`,
`ANTHROPIC_BASE_URL`, die Bedrock-/Vertex-Schalter sowie `CARGO_*`/`RUSTUP_*`
(vollständige Liste in `src/main.ts`).

Claude Code verwendet ein **privates Konfigurationsverzeichnis**
`<state>/claude` (`CLAUDE_CONFIG_DIR`); persönliche `~/.claude`-Einstellungen,
Skills und Logins werden nicht übernommen. Varianten:

1. API-Schlüssel: `ANTHROPIC_API_KEY` in der Umgebung des Sidecars setzen.
2. Claude-Abo: einmalig im privaten Verzeichnis anmelden, z. B.
   `CLAUDE_CONFIG_DIR=<state>/claude node_modules/@anthropic-ai/claude-agent-sdk-<plattform>/claude`
   und dort `/login` ausführen.

Das Factory-Modell-Gateway wird noch nicht genutzt (Entscheidung E2 im
Entwurf): Seine Anthropic-Route passt nicht zum Pfadschema von Claude Code.

## Betrieb mit dem Runner

```sh
factory-runner … --agent-backend claude-code --claude-sidecar backends/claude-code \
  [--claude-sidecar-port 0]
```

- Der Runner startet `node src/main.ts` (Node über `FACTORY_NODE_BIN` oder
  `PATH`), legt Registrierung und Zustand in `claude-code-<runner-id>/` neben
  dem Journal ab und wartet, bis `/v1/info` antwortet. Endet der Sidecar,
  beendet sich auch der Runner; umgekehrt wird der Sidecar mit dem Runner
  beendet, auch wenn der Runner hart abbricht (`--exit-on-stdin-eof`).
- `--claude-sidecar-port 0` (Standard) vergibt beim ersten Start einen freien
  Port und nutzt ihn danach wieder (`claude-code-<runner-id>/port`), weil
  laufende Ausführungen den Endpunkt im Journal festhalten.
- Der Sidecar liest `prompts/` relativ zu seinem Ordner und muss daher im
  Repository-Baum liegen.
- Nicht kombinierbar mit `--opencode-registration`, `--managed-opencode` und
  `--containment`.
- Der Runner meldet `agent-backend-claude-code-v1` und lässt
  `session_prompt_queue`/`session_prompt_steering` weg.
- Nur Anthropic-Modelle: Andere Modellzugänge scheitern beim Anlegen der
  Session mit einer klaren Meldung.
- Baseline-Regeln des Runners: `read`, `glob`, `grep`, `list`, `edit`, `bash`,
  `todowrite`, `task` erlaubt; alles andere wird gefragt. Die Regeln der
  Factory-Session (z. B. Read-only `* deny`) folgen danach und gewinnen.
- Prompts aus `prompts/` bleiben unverändert. Zusätzlich hängt der Sidecar
  `prompts/shared/claude-code-tools.md` an den Claude-Code-Systemprompt an
  (Zuordnung der OpenCode-Toolnamen, z. B. `question` → `AskUserQuestion`).

## Start (eigenständig)

```sh
node src/main.ts --registration /pfad/sidecar.json --state /pfad/sidecar-state \
  [--port 0] [--claude /pfad/zum/claude-binary]
```

- Bindet ausschließlich an `127.0.0.1`; `--port 0` lässt das Betriebssystem
  einen freien Port wählen.
- Erzeugt pro Start ein zufälliges Token und schreibt
  `{"url","token","protocol":"agent-backend-v1","pid"}` atomar mit Modus
  `0600` in die Registrierungsdatei. Das Token erscheint nicht in Logs oder
  Prozessargumenten.
- Jede Anfrage braucht `Authorization: Bearer <token>`,
  `x-agent-backend-protocol: 1` und den Host `127.0.0.1:<port>`.
- Zustand (Sessions, angenommene Prompt-IDs, Transkript im Archivschema)
  liegt in `<state>/sessions/*.json` mit Modus `0600`.

## Verhalten

- **Sessions:** Die Factory-Session-ID bleibt erhalten; die Claude-Session-UUID
  wird aus ihren 32 Hex-Zeichen abgeleitet. Folge-Prompts setzen die Session
  mit `resume` fort. Prompts sind per ID idempotent (gleiche ID mit anderem
  Inhalt → 409).
- **Arbeitsverzeichnis:** `cwd` ist der übergebene Worktree. Datei-Tools mit
  Pfaden außerhalb (auch über Symlinks) werden verweigert.
  `settingSources: []`: Repository-eigene `.claude/settings.json` können keine
  Freigaben einschleusen.
- **Permissions:** Ein `PreToolUse`-Hook wertet die vom Runner übergebenen
  Regeln aus (`allow`/`deny`/`ask`, letzte passende Regel gewinnt). Ohne
  passende Regel wird gefragt: Die Anfrage erscheint unter
  `/v1/sessions/{id}/requests?kind=permission` und wartet auf die Antwort des
  Runners. Der Sidecar erteilt keine eigenen Freigaben; `always` gilt nur
  für die eine Anfrage.
- **Agentenfragen:** `AskUserQuestion` wird zum Formular
  (`kind=form`) im Factory-Format; Mehrfachauswahl wird mit `, ` verbunden.
- **`factory_handoff`:** In-process-MCP-Tool `mcp__factory__factory_handoff`,
  nur wenn die Session-Regeln `factory_handoff`/`*`/`ask` enthalten und keine
  Direct-Session vorliegt. Der Aufruf erzeugt eine Permission-Anfrage mit
  `action: "factory_handoff"` und `metadata.factory_handoff`, genau wie das
  OpenCode-Plugin. Die Beschreibung stammt unverändert aus
  `prompts/shared/factory-handoff-tool.md`.
- **Git:** `git push`, `git switch`/`checkout` auf andere Branches,
  Branch-Änderungen und `update-ref` werden im Bash-Tool verweigert.
- **Transkript:** Nachrichten werden ins bestehende Archivschema projiziert.
  Tools ohne passende Abbildung (z. B. `mcp__*`, zusätzliche Eingabefelder,
  Subagent-Verläufe) erscheinen als Klartext-Part `[claude-code:…]`.
  Nichts wird verworfen.

## Bekannte Lücken

- Nicht gegen ein echtes Claude-Code-Binary mit Modell geprüft. Die Tests
  simulieren die SDK-Query. Insbesondere offen: ob die Hook-Entscheidung
  `ask` auch bei Tools, die Claude Code sonst selbst erlaubt (z. B. `Read`),
  `canUseTool` auslöst.
- Der Git-Schutz prüft die Bash-Kommandozeile lexikalisch. Aliase, Skripte
  oder `eval` werden nicht erkannt. Echte Durchsetzung bleibt Aufgabe der
  Laufzeitumgebung (keine Push-Zugangsdaten). Bash selbst ist nicht auf den
  Worktree beschränkt.
- Keine Prompt-Warteschlange (`delivery: queue` → 400; der Runner stellt
  Formular-Fortsetzungen als `steer` zu), keine manuelle Compaction (der
  Runner meldet sie als abgelehnt), keine Kind-Sessions (Subagents erscheinen
  inline), kein MCP aus der Factory, keine Repo-/Factory-Skills, kein
  Terminal-Attach. `capabilities` in `/v1/info`: `session_archive`,
  `session_lifecycle`.
- Archivieren (`POST …/archive`) setzt nur `time.archived`. Löschen
  (`DELETE /v1/sessions/{id}`) ist nur für inaktive Sessions erlaubt und
  entfernt auch das Claude-Transkript.
- Offene Anfragen überleben keinen Sidecar-Neustart. Ein laufender Turn wird
  beim Neustart als `failed` markiert; angenommene, noch nicht zugestellte
  Prompts werden erneut zugestellt. Scheitert der Start dreimal, werden sie
  als fehlgeschlagen gemeldet.
- `CLAUDE.md` des Repositorys wird wegen `settingSources: []` nicht geladen.
- Kein SSE: Der Runner fragt den Zustand per Polling ab.
