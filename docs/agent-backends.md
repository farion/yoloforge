# Austauschbare Agenten-Backends (Fork-Entwurf)

Status: **Phasen 0–5 umgesetzt**, Abschlussbericht in §9. Die Abschnitte 1–8
sind der Entwurf; Abweichungen stehen in den Umsetzungsständen §3.4, §3.5
und §6.1.
Ziel: Agenten-Backends austauschbar machen, Claude Code als erstes
alternatives Backend über einen Sidecar-Prozess anbinden. OpenCode bleibt
Standard und unverändert funktionsfähig.

Grundlage: Codestand dieses Branches, `docs/architecture.md`,
`docs/protocol.md`, `docs/managed-opencode.md` sowie die offizielle Doku des
Claude Agent SDK (TypeScript, `@anthropic-ai/claude-agent-sdk` 0.3.337 laut
npm-Registry, gelesen am 2026-12-08). Quellen stehen bei den jeweiligen
Abschnitten. Aussagen mit „ungeprüft" wurden weder gelesen noch ausgeführt.

## 1. Kopplungsanalyse

### 1.1 Zentrale Erkenntnisse

1. **Ein einziger Client.** Alle Agentenaufrufe laufen über
   `factory_opencode::OpenCodeClient` (`crates/factory-opencode/src/lib.rs`).
   Es gibt keine Event-Subscription; der Runner pollt (Session, Message,
   `active`, `inbox`, `form`, `permission`) und gleicht mit seinem Journal ab.
   Das erleichtert einen zweiten Client erheblich.
2. **Factory vergibt deterministische IDs.** Session `ses_factory_<uuid>`,
   Prompt `msg_factory_<uuid>`, Queue `msg_factory_queue_<uuid>`, Compaction
   `msg_factory_compact_<uuid>` (`factory-core/src/lib.rs:101,1028-1031`,
   `factory-protocol/src/lib.rs:677`). Idempotenz und Wiederanlauf beruhen
   darauf, dass das Backend diese IDs übernimmt und per Read-back bestätigt.
3. **Das „Archivformat" ist OpenCode-V2-JSON.** `NativeArchiveMessage::from_wire`
   (`factory-core/src/native_archive.rs`) ist ein geschlossener, versionierter
   Adapter (`ADAPTER_VERSION = 1`), der Nachrichten relational in Factory-SQL
   (`factoryd/src/store/native_archive_storage.rs`) und im Runner-Journal
   (`factory-runner/src/journal/archive_outbox.rs`) zerlegt. Unbekannte
   Nachrichtentypen, Part-Typen, Tool-Namen und Tool-Input-Felder werden
   **abgewiesen** (`schema.rs::TOOL_INPUT_FIELDS`).
4. **GUI und Android rendern dieses JSON direkt** (`factory-gui/src/conversation.rs`,
   `conversation/native_blocks.rs`; Android `OpenCodeTranscript.java`,
   `ConversationHistory.java`). Neutral ist bisher nur `SessionExcerpt`/
   `ExcerptMessage {id, kind, text, truncated}`.
5. **Fragen/Permissions** sind `ExternalQuestion {kind: Form|Permission,
   payload}`; der Payload folgt dem V2-Schema (`factory-core/src/native_questions.rs`).
   Antworten: Permission `{"decision":"once|always|reject"}`, Form `{feld: wert}`.
6. **`factory_handoff` und Direct-Tools sind OpenCode-Plugins**
   (`factory-runner/src/direct_intent_tool.js`, eingebettet in
   `managed_opencode.rs:314`). Das Tool ruft `ctx.permission.assert` auf;
   dadurch entsteht eine Permission-Anfrage mit `action: "factory_handoff"`,
   die der normale Fragenfluss an die Factory weiterreicht.
7. **Capabilities existieren bereits.** Der Runner registriert Strings
   (`factory-runner/src/main.rs:779-806`); der Server liefert Aufträge nur an
   Runner mit passender Fähigkeit. Managed-only-Fähigkeiten (Directs,
   Repo-Skills, MCP, Factory-Skills) werden bereits bedingt gemeldet.
8. **factoryd nutzt OpenCode zusätzlich als Credential-Tresor, OAuth-Broker
   und Modellkatalog** sowie für den zentralen Merger. Das ist kein
   Runner-Backend und bleibt außerhalb des Umfangs.

### 1.2 Datei → Fähigkeit

| Datei | Genutzte OpenCode-Fähigkeit |
| --- | --- |
| `crates/factory-opencode/src/lib.rs` | Gesamte V2-HTTP-API: Status/Version, Sessions (create/get/delete/children/archive/permissions), Prompts (steer/queue, Bilder/Dateien), Messages, Inbox, Active, Interrupt, Forms/Permissions (detail/reply), Compaction, Skills, MCP (Status/Connect), Default-Modell, Terminal-Attach, Permission-Regelsätze |
| `crates/factory-opencode/src/excerpt.rs` | Projektion OpenCode-Seite → `ExcerptMessage` + Aktivitätszeile |
| `crates/factory-opencode/src/distribution.rs` | Download/Prüfsumme des OpenCode-Binaries |
| `factory-runner/src/agent.rs` | Session-Lebenszyklus, Prompt-Zustellung inkl. Queue/Steering, Rekonziliation über `session`/`message`/`active`/`inbox`, Interrupt (Pause), Permission-Regeln (`session_permissions`, `discussion_permissions`, Handoff `ask`), Repo-Skills, Excerpt, Archiv-Flag |
| `factory-runner/src/managed_opencode.rs` | Prozessstart/Isolation (HOME/XDG, Loopback, Passwort), Konfiguration (Provider über Model-Gateway, Policies), Plugins (`factory_handoff`, Direct-Tools, Build-Cache), Workspace-Validierung |
| `factory-runner/src/questions.rs` | Forms/Permissions lesen, beantworten, Antwort rekonziliieren, Fortsetzungs-Prompt per Queue |
| `factory-runner/src/compaction.rs` | Manuelle Compaction mit eigener ID, Statusabgleich |
| `factory-runner/src/archive.rs` | Seitenweiser verlustfreier Nachrichtenexport, Kind-Sessions, Archivieren, Löschen nach Quittung |
| `factory-runner/src/attach.rs` | Readiness (Integrationen, MCP), OpenCode-TUI auf Session/Projekt öffnen |
| `factory-runner/src/local_mcp.rs` | Lokale/Remote-MCP verbinden, Status, Probe |
| `factory-runner/src/containment.rs` | Docker-Container der Agenten-Runtime einfrieren; bindet an den Endpoint |
| `factory-runner/src/recovery.rs`, `presence.rs` | Lesender Abgleich nach Journalverlust; Session-Titel/Präsenz |
| `factory-runner/src/input_files.rs`, `input_purges.rs`, `draft_reset.rs`, `direct_cleanup.rs` | Inbox lesen, Sessions löschen (inkl. Kind-Prüfung) |
| `factory-runner/src/main.rs`, `setup.rs`, `heartbeat.rs` | Args `--opencode-registration`/`--managed-opencode`/`--containment`, Status für Registrierung, Capabilities |
| `factory-runner/src/journal/*` | Persistiert natives Archiv-JSON (Outbox), Endpoint-Bindung |
| `factoryd/src/managed_opencode.rs` | Zentrale OpenCode-Instanz (Prozess, Version) |
| `factoryd/src/model_gateway*.rs` | Credential-/OAuth-Speicher in OpenCode; Relay-Routen `responses`, `chat/completions`, `messages` (Anthropic), Gemini |
| `factoryd/src/factory_merger.rs` | Zentraler Merger als OpenCode-Session |
| `factoryd/src/store/native_archive*.rs`, `agent_handoff.rs` | Speicherung des nativen Archivs; Handoff-Permission |
| `factory-core/src/native_archive.rs`, `native_questions.rs`, `harness.rs` | Geschlossene Schemas für Nachrichten, Fragen, Harness-Konfiguration |
| `factory-protocol/src/lib.rs`, `models.rs`, `desktop.rs` | `OpenCodeStatus` im Runner-Report, `ArchivedMessage.message: Value`, `runtime_package()` mit OpenCode-Paketnamen |
| `factory-gui/src/conversation*.rs`, `dialogs.rs`, `model.rs`, `directs.rs` | Rendering des nativen JSON, Antwortformate, feste „OpenCode"-Texte |
| `android/.../OpenCodeTranscript.java`, `OpenCodeQuestion.java`, `ConversationHistory.java`, `ConversationQuestions.java`, `OpenCodeWorkingDots.java` | Wie GUI |

### 1.3 Fähigkeitsgruppen (vom Runner tatsächlich genutzt)

| Gruppe | Client-Methoden |
| --- | --- |
| Status | `status`, `endpoint`, `readiness`, `default_model` |
| Session-Lebenszyklus | `create_session`, `session`, `active`, `delete_session`, `ensure_no_session_children`, `session_children`, `set_session_archived`/`archive_session` |
| Prompts/Anhänge | `prompt_with_materialized_files` (steer/queue), `queue_prompt_with_files`, `steer_inbox_prompt` |
| Nachrichtenabruf | `message`, `session_items(inbox/assistant)`, `excerpt`, `archive_page` |
| Permissions | Regelsätze bei `create_session`, `set_session_permissions`, `session_items(permission)`, `question_detail`, `reply_question` |
| Agentenfragen | `session_items(form)`, `question_detail`, `reply_question` |
| `factory_handoff` | Plugin + Permission-Regel `ask` + normaler Permission-Fluss |
| Compaction | `compact`, `compaction_state` |
| Archiv | `archive_page`, `session_children`, `archive_session`, `delete_session` |
| MCP | `local_mcp_statuses`, `connect_local_mcp`, `connect_remote_mcp`, `remove_local_mcp_probe` |
| Skills | `repo_skill_paths`, Skill-Regeln in `session_permissions` |
| Modell/Provider | Session-Feld `model {providerID,id}`; Provider-Konfiguration über Gateway in `managed_opencode.rs` |
| Interrupt/Pause | `interrupt`, danach Rekonziliation über `session.outcome`, `active`, `inbox` |
| Terminal | `terminal_command`, `project_terminal_command` |

## 2. Claude Agent SDK: Abbildbarkeit

Quellen: <https://code.claude.com/docs/en/agent-sdk/typescript.md>,
`sessions.md`, `permissions.md`, `user-input.md`, `streaming-vs-single-mode.md`,
`agent-loop.md`, `hooks.md`, `skills.md`, `configuration.md`, `hosting.md`
(alle unter `https://code.claude.com/docs/en/agent-sdk/`).

- **Sessions:** `query()` mit `sessionId` (eigene UUID), `resume`, `forkSession`,
  `persistSession`. Transkripte als JSONL unter `$CLAUDE_CONFIG_DIR/projects/`.
  Lesen über `listSessions`, `getSessionMessages`, `getSessionInfo`. Die
  frühere V2-Session-API (`unstable_v2_*`) wurde in 0.3.142 entfernt.
- **Prompts:** Streaming-Input (`AsyncIterable<SDKUserMessage>`), Bilder als
  Base64-Content-Block; `priority` `now|next|later` für Nachrichten während
  laufender Tools. Dokument-Blöcke: nicht dokumentiert gefunden.
- **Ausgabe:** `assistant`, `user`, `system/init`, `system/compact_boundary`,
  `system/status`, `stream_event` (optional), `result` mit `usage`,
  `modelUsage`, `total_cost_usd`, `stop_reason`, `permission_denials`.
- **Permissions:** Reihenfolge Hooks → Deny → Ask → Modus → Allow → `canUseTool`.
  `canUseTool` darf beliebig lange warten (kein Timeout). Achtung: Bei
  `bypassPermissions` oder Bare-Allow-Regeln wird `canUseTool` nicht gerufen.
- **Fragen:** `AskUserQuestion` läuft über `canUseTool`; Antwort per
  `updatedInput.answers`. 1–4 Fragen, 2–4 Optionen, nicht in Subagents.
- **Eigene Tools:** `createSdkMcpServer` + `tool()` (in-process), Namen
  `mcp__<server>__<tool>`.
- **Interrupt:** `query.interrupt()` nur im Streaming-Input-Modus; Session
  bleibt fortsetzbar.
- **Compaction:** automatisch; manuell per Prompt `/compact`; Marker
  `compact_boundary`; Hooks `PreCompact`/`PostCompact`.
- **Modell/Auth:** `model`, `fallbackModel`, `setModel()`, `env`
  (ersetzt die Umgebung), `ANTHROPIC_BASE_URL`, `pathToClaudeCodeExecutable`.
  `settingSources: []` isoliert von Nutzer-/Projekteinstellungen.
- **Skills/Subagents:** `SKILL.md` über `settingSources` bzw. Option `skills`;
  `agents`-Option. Subagents laufen in derselben Session (`parent_tool_use_id`),
  nicht als eigene Sessions.
- **Arbeitsverzeichnis:** `cwd`, `additionalDirectories`, `sandbox` (Details
  ungelesen). `disallowedTools: ["Bash(git push *)"]` ist umgehbar
  (`/usr/bin/git push`); daher zusätzlich `PreToolUse`-Hook mit Deny.

**Lizenz (offene Frage, keine Rechtsberatung):** Das SDK ist proprietär
(„© Anthropic PBC. All rights reserved", Commercial Terms of Service) und
bringt ein natives Claude-Code-Binary mit. Der Entwurf hält es deshalb
strikt **außerhalb** des GPLv3-Codes: separater Prozess, eigenes Verzeichnis,
keine Vendorisierung, keine Abhängigkeit im Rust-Workspace, Installation durch
den Nutzer per `npm ci`. Ob das für die Weitergabe genügt, muss vor einem
Release geklärt werden.

## 3. Entwurf: Crate `factory-agent-backend`

### 3.1 Leitlinien

- Neues Crate, keine Änderung von `factory-opencode`.
- **Minimaler gemeinsamer Nenner** als Pflicht-Trait; alles andere als
  optionale Teil-Traits, abgefragt über `Option<&dyn …>`. Fehlt eine
  Fähigkeit, liefert der Aufruf `None`, und der Runner meldet einen konkreten
  Fehler (z. B. „Compaction wird vom Backend claude-code nicht unterstützt").
  Nichts wird simuliert.
- **Neutrales Wire-Format = bestehender Factory-Vertrag.** Nachrichten,
  Fragen und Antworten verwenden die bereits versionierten, validierten
  Factory-Schemas (`NativeArchiveMessage` v1, `NativeQuestionPayload`).
  Sie sind faktisch das, was Factory-DB, GUI und Android heute speichern und
  darstellen. Damit braucht es weder Datenbankmigration noch Umbau von GUI
  und Android. Alles, was ein Backend nicht in dieses Schema abbilden kann,
  wird als `text`-Part mit Klartext übertragen (siehe Abschnitt 6).
- Session-Metadaten werden typisiert (`SessionInfo`), damit der Runner nicht
  mehr OpenCode-Feldpfade wie `s["metadata"]["factory_command"]` liest.

### 3.2 Typen

```rust
pub enum BackendKind { OpenCode, ClaudeCode }

/// Wird an die Factory als Runner-Capability gemeldet.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    PromptQueue,        // queue/steer, Inbox
    Compaction,         // manuelle Compaction mit eigener ID
    SessionArchive,     // archiviert-Flag
    SessionDelete,
    ChildSessions,      // Subagents als eigene Sessions
    PermissionUpdate,   // Regelsatz einer laufenden Session ändern
    RepoSkills,
    FactorySkills,
    LocalMcp,
    RemoteMcp,
    FactoryHandoff,
    DirectTools,
    TerminalAttach,
    ProviderReadiness,
}

pub struct BackendStatus { pub state: Readiness, pub version: String }
pub enum Readiness { Ready, Unavailable, Unsupported }

pub struct SessionSpec<'a> {
    pub id: &'a str,              // ses_factory_<uuid>
    pub directory: &'a Path,      // Worktree, einziges Arbeitsverzeichnis
    pub command: &'a str,         // factory_command
    pub model: ModelRef<'a>,      // provider_id + model_id
    pub policy: &'a [PolicyRule], // neutrale Regeln, s. u.
    pub direct: bool,
    pub stream_branch: &'a str,   // für Git-Schutz
}

pub struct SessionInfo {
    pub id: String,
    pub directory: PathBuf,
    pub command: Option<String>,
    pub model: Option<(String, String)>,
    pub outcome: Option<Outcome>, // Idle | Interrupted | Failed | Running
    pub title: Option<String>,
    pub parent: Option<String>,
}

/// Gleiche Semantik wie die heutigen OpenCode-Regeln.
pub struct PolicyRule { pub action: String, pub resource: String, pub effect: Effect }
pub enum Effect { Allow, Deny, Ask }

pub struct PromptInput<'a> {
    pub id: &'a str,
    pub text: &'a str,
    pub images: &'a [PromptImage],
    pub files: &'a [PromptFile],
    pub delivery: Delivery, // Steer | Queue
    pub materialized: bool,
}
```

`PolicyRule.action` verwendet das heutige Vokabular (`read`, `glob`, `grep`,
`edit`, `write`, `bash`, `question`, `skill`, `factory_handoff`,
`<mcp>_*`, `*`). Jedes Backend übersetzt es selbst. `factory_opencode::
session_permissions` bleibt die Quelle; die OpenCode-Implementierung reicht
die Regeln unverändert durch.

### 3.3 Trait

```rust
#[async_trait::async_trait]
pub trait AgentBackend: Send + Sync {
    fn kind(&self) -> BackendKind;
    fn endpoint(&self) -> &str;
    fn capabilities(&self) -> &HashSet<Capability>;
    async fn status(&self) -> BackendStatus;

    async fn create_session(&self, spec: &SessionSpec<'_>) -> Result<()>;
    async fn session(&self, id: &str) -> Result<Option<SessionInfo>>;
    async fn active(&self, id: &str) -> Result<bool>;
    async fn interrupt(&self, id: &str) -> Result<()>;

    async fn submit_prompt(&self, session: &str, prompt: &PromptInput<'_>) -> Result<()>;
    /// Natives Factory-Nachrichtenschema (NativeArchiveMessage v1).
    async fn message(&self, session: &str, id: &str) -> Result<Option<Value>>;
    async fn latest_assistant(&self, session: &str) -> Result<Option<Value>>;
    async fn archive_page(&self, session: &str, cursor: Option<&str>)
        -> Result<(Vec<Value>, Option<String>)>;
    async fn excerpt(&self, session: &str, prompt_id: &str)
        -> Result<(Vec<ExcerptMessage>, bool, Option<String>)>;

    /// Offene Forms/Permissions im NativeQuestionPayload-Schema.
    async fn pending(&self, session: &str, kind: QuestionKind) -> Result<Vec<Value>>;
    async fn question_detail(&self, session: &str, kind: QuestionKind, id: &str)
        -> Result<Option<Value>>;
    async fn reply(&self, session: &str, kind: QuestionKind, id: &str, answer: &Value)
        -> Result<QuestionState>;

    fn prompt_queue(&self) -> Option<&dyn PromptQueue> { None }
    fn compaction(&self) -> Option<&dyn Compaction> { None }
    fn lifecycle(&self) -> Option<&dyn SessionLifecycle> { None } // archive, delete, children
    fn permissions(&self) -> Option<&dyn PermissionUpdate> { None }
    fn skills(&self) -> Option<&dyn RepoSkills> { None }
    fn mcp(&self) -> Option<&dyn McpConfig> { None }
    fn terminal(&self) -> Option<&dyn TerminalAttach> { None }
    fn readiness(&self) -> Option<&dyn ProviderReadiness> { None }
}
```

Die Teil-Traits übernehmen 1:1 die heutigen Methoden, z. B.
`PromptQueue { inbox, steer_inbox_prompt }`, `Compaction { compact,
compaction_state }`, `SessionLifecycle { set_archived, delete,
ensure_no_children, children }`. `ObservationReadFailed` wandert in das neue
Crate (Re-Export in `factory-opencode` bleibt für Upstream-Kompatibilität).

Erzeugung: `factory_agent_backend::connect(&BackendConfig) -> Box<dyn AgentBackend>`;
OpenCode-Implementierung in `factory-agent-backend/src/opencode.rs` kapselt
`OpenCodeClient` ohne Logikänderung, Claude-Code-Client in `src/sidecar.rs`
(Phase 3).

`async_trait` wird nur benötigt, wenn `dyn AgentBackend` verwendet wird; ob
der Workspace es schon führt, wird in Phase 1 geprüft. Alternative ohne neue
Abhängigkeit: `enum Backend { OpenCode(..), Sidecar(..) }` mit statischem
Dispatch – bei zwei Implementierungen gleichwertig und kleiner. **Empfehlung:
Enum**, Trait als Vertrag für beide Varianten.

### 3.4 Umsetzungsstand Phase 1 (verbindlich gegenüber 3.2/3.3)

Entscheidungen E1–E4 wurden bestätigt. Abweichend vom Entwurf, um den
Upstream-Diff klein und das Verhalten unverändert zu halten:

- `AgentBackend` (`crates/factory-agent-backend/src/lib.rs`) übernimmt Namen
  und Signaturen der bisher vom Runner genutzten `OpenCodeClient`-Methoden.
  Auch das **Session-Objekt** bleibt `serde_json::Value` im bestehenden
  Schema (`id`, `metadata.factory_command`, `location.directory`,
  `model.providerID/id`, `outcome`, `title`, `parentID`, `permissions`);
  ein typisiertes `SessionInfo` entfällt vorerst (43 Feldzugriffe im Runner).
- `session_items(kind)` akzeptiert genau `inbox`, `form`, `permission` und
  `LATEST_ASSISTANT`.
- Optionale Fähigkeiten sind Trait-Methoden mit Standardimplementierung, die
  den Fehler `Unsupported {backend, capability}` liefert; `supports()` fragt
  vorher ab. `Option<&dyn …>` scheidet aus, weil `async fn` in Traits nicht
  objektsicher ist.
- `Backend` ist ein Enum mit statischem Dispatch; Phase 1 enthält nur
  `Backend::OpenCode`. `Backend::from_registration` wird in Phase 3 anhand
  des Felds `protocol` der Registrierungsdatei zwischen OpenCode und Sidecar
  unterscheiden, sodass keine weiteren Aufrufstellen im Runner geändert werden.
- `managed_opencode.rs` bleibt bewusst bei `OpenCodeClient`: Es verwaltet den
  OpenCode-Prozess selbst und ist Teil des OpenCode-Backends.
- `factory_handoff`/Direct-Tools sind keine Trait-Methoden: Sie laufen über
  den normalen Permission-Fluss und sind Sache der Backend-Konfiguration.

### 3.5 Umsetzungsstand Phase 3

- `SidecarClient` (`crates/factory-agent-backend/src/sidecar.rs`) ist die
  zweite `AgentBackend`-Implementierung (`Backend::Sidecar`,
  `BackendKind::ClaudeCode`). `Backend::from_registration` wählt sie, wenn
  die Registrierungsdatei `protocol: "agent-backend-v1"` enthält; ohne
  `protocol` bleibt es OpenCode.
- Capabilities: `SessionArchive`, `SessionLifecycle`. Kind-Sessions gibt es
  nicht (leere Liste). `queue_prompt_with_files` stellt als `steer` zu, weil
  der Runner es nur für Fortsetzungen nach beantworteten Formularen nutzt.
  Compaction meldet der Runner ohne Capability als `Rejected`.
- `create_session` lehnt Nicht-Anthropic-Modelle ab und sendet die
  Baseline-Regeln des Runners (`baseline_rules()`) getrennt von den
  Session-Regeln. Der Sidecar wertet `[...baseline, ...permissions]` aus und
  gibt nur `permissions` zurück, damit die exakten Vergleiche im Runner
  (z. B. Read-only) unverändert gelten.
- Archivseiten werden mit `NativeArchiveMessage::from_wire` geprüft; nicht
  abbildbare Nachrichten ersetzt der Client durch eine synthetische
  Klartext-Nachricht mit gleicher ID (E1).
- Der Excerpt nutzt die bestehenden Helfer aus `factory_opencode::excerpt`
  (dafür öffentlich gemacht).
- Runner: `--agent-backend opencode|claude-code`, `--claude-sidecar <dir>`,
  `--claude-sidecar-port <n>`; Start und Überwachung in
  `crates/factory-runner/src/claude_sidecar.rs`. Registrierung meldet
  `agent-backend-claude-code-v1` und lässt die Queue-/Steering-Capabilities
  weg.
- Prompts: unverändert; einzige Zusatzdatei
  `prompts/shared/claude-code-tools.md`, vom Sidecar an den
  Claude-Code-Systemprompt (`preset: claude_code`) angehängt.

## 4. Sidecar-Protokoll `agent-backend-v1`

### 4.1 Transport und Sicherheit

- HTTP/1.1 + JSON, **nur `127.0.0.1`**, Port fest konfiguriert oder `0`
  (vom Betriebssystem vergeben).
- Beim Start erzeugt der Sidecar ein zufälliges Token (32 Byte, Base64url)
  und schreibt `{"url","token","protocol":"agent-backend-v1","pid"}` atomar
  in eine vom Runner vorgegebene Registrierungsdatei mit Modus `0600` (gleiches
  Muster wie die OpenCode-Registrierung). Token nie in Logs oder argv.
- Jede Anfrage: `Authorization: Bearer <token>` (konstantzeitiger Vergleich),
  `x-agent-backend-protocol: 1`. `Host` muss `127.0.0.1:<port>` sein
  (Schutz gegen DNS-Rebinding), keine CORS-Header, Body-Limit 8 MiB.
- Kein SSE in v1: Der Runner arbeitet bereits pollend mit Rekonziliation,
  Live-Events sind laut `architecture.md` ohnehin nicht dauerhaft. SSE
  (`GET /v1/events`) ist für v2 reserviert.

### 4.2 Endpunkte

| Methode und Pfad | Zweck |
| --- | --- |
| `GET /v1/info` | `{protocol, backend:"claude-code", version, sdk_version, capabilities:[…]}` |
| `POST /v1/sessions` | `SessionSpec` als JSON; idempotent per `id`, abweichende Payload → 409 |
| `GET /v1/sessions/{id}` | `SessionInfo` oder 404 |
| `DELETE /v1/sessions/{id}` | nur inaktive Sessions (sonst 409); entfernt Sitzungsdatei und Claude-Transkript |
| `POST /v1/sessions/{id}/archive` | `{archived:bool}`; setzt bzw. entfernt `time.archived` |
| `GET /v1/active` | `{data:{"<id>":true}}` |
| `POST /v1/sessions/{id}/prompts` | `{id,text,images,files,delivery}`; idempotent per Prompt-`id`, Antwort enthält `id` und `text` zur Read-back-Prüfung |
| `GET /v1/sessions/{id}/inbox` | angenommene, noch nicht zugestellte Prompts `{id,type,delivery,payload:{text,metadata}}` |
| `GET /v1/sessions/{id}/messages?cursor&limit≤64&order&type` | Seite im Archivschema; `type=assistant&order=desc&limit=1` ersetzt `LATEST_ASSISTANT` |
| `GET /v1/sessions/{id}/messages/{mid}` | eine Nachricht oder 404 |
| `GET /v1/sessions/{id}/requests?kind=permission\|form` | offene Anfragen |
| `GET /v1/sessions/{id}/requests/{rid}` | Details oder 404 |
| `POST /v1/sessions/{id}/requests/{rid}/reply` | Permission `{decision}`, Form `{answer}`; 400 = abgewiesen |
| `POST /v1/sessions/{id}/interrupt` | Interrupt |
| `POST /v1/sessions/{id}/compact` | nur mit Capability `Compaction` |

Fehler: `{code, message}`; 400 abgewiesen, 401 Token, 404 unbekannt,
409 Konflikt, 503 nicht bereit. Statuscodes entsprechen der Semantik, die
`OpenCodeClient` heute auswertet (404 = „nicht vorhanden", nie „leer").

### 4.3 Dauerhaftigkeit im Sidecar

Der Sidecar journalisiert in seinem privaten Zustandsverzeichnis:
Factory-Session-ID ↔ Claude-Session-UUID (deterministisch aus den 32 Hex-
Zeichen der Factory-ID abgeleitet und als `sessionId` übergeben), angenommene
Prompt-IDs samt Payload-Hash, Arbeitsverzeichnis, Modell und Regelsatz.
Transkripte liefert das SDK selbst (unter `~/.claude/projects/` des Nutzers, siehe §9.6).
Offene `canUseTool`-Callbacks überleben einen Sidecar-Neustart **nicht** –
das entspricht dem im OpenCode-Labor beobachteten Verhalten und wird vom
bestehenden Rekonziliationspfad (Zustand `unknown`, kein blindes Wiederholen)
abgedeckt.

## 5. Abbildung OpenCode ↔ Claude Code

| Fähigkeit | OpenCode heute | Claude Code (Sidecar) | Lücke / Umgang |
| --- | --- | --- | --- |
| Status/Version | `/api/info` | `/v1/info` | – |
| Session anlegen | `POST /api/session` mit eigener ID | `query({sessionId, cwd, model, settingSources:[]})` | ID-Format: UUID aus Factory-ID ableiten; Mapping im Sidecar-Journal |
| Session fortsetzen | gleiche Session, neuer Prompt | `resume` / offene Streaming-Query | – |
| Prompt steer/queue | `delivery: steer/queue`, Inbox | Streaming-Input, `priority` | Semantik von `priority` gegenüber `steer` **ungeprüft**; bis dahin Capability `PromptQueue` = aus |
| Bilder | `files[].uri` (Data-URI) | Base64-Image-Block | – |
| Dateien | Text/PDF/JSON als Anhang | Runner materialisiert bereits in den Worktree; nur Pfade im Text | PDF-Block ungeprüft → nur materialisiert |
| Nachrichtenabruf | `/message`, paginiert | `getSessionMessages` + Projektion ins Archivschema | Projektion verlustbehaftet → Klartext-Fallback (Abschnitt 6) |
| Aktiv-Status | `/api/session/active` | Sidecar kennt laufende Queries | – |
| Interrupt | `/interrupt?resume=false` | `query.interrupt()` | Wie heute keine Zusage über Prozessruhe |
| Permissions | Regeln `allow/deny/ask` | Hooks (Deny) + `canUseTool`; `permissionMode: "default"`, nie `bypassPermissions`, keine Allow-Regeln im SDK | `allow` aus der Factory-Policy wird im Sidecar entschieden, nicht im SDK, damit `canUseTool` nicht verdeckt wird |
| Permission-Anfrage | `/permission` | `canUseTool` wartet, Sidecar stellt Anfrage unter `/requests` bereit | Payload im `NativeQuestionPayload`-Schema |
| Agentenfragen | Forms | `AskUserQuestion` → Form mit Auswahlfeldern | Max. 4 Fragen/4 Optionen; in Subagents nicht verfügbar |
| `factory_handoff` | Plugin + `permission.assert` | In-process MCP-Tool `mcp__factory__factory_handoff`, Handler erzeugt Permission-Anfrage `action:"factory_handoff"` und wartet | Archiv-Toolname wird auf `factory_handoff` normalisiert |
| Direct-Tools | Plugin | analog möglich | Phase später; Capability `DirectTools` aus |
| Compaction | `POST /compact` mit ID | Prompt `/compact`, `compact_boundary` | ID-Zuordnung durch Sidecar; zunächst Capability aus |
| Archiv-Flag | `archived` | nur Sidecar-Metadatum | einfach umsetzbar; zunächst aus |
| Löschen | `DELETE` | JSONL-Datei löschen | zunächst aus (Datenverlustrisiko) |
| Kind-Sessions | eigene Sessions | Subagents inline (`parent_tool_use_id`) | `ChildSessions` aus; Subagent-Inhalte inline als Klartext |
| MCP | `/api/experimental/mcp` | `mcpServers` (stdio/http) | Detailtypen ungelesen; zunächst aus |
| Repo-/Factory-Skills | Skill-Regeln | Option `skills`, `.claude/skills` | Pfadmodell verschieden; zunächst aus |
| Modell/Provider | Provider über Factory-Gateway | `model`; Auth s. u. | siehe Risiko R3 |
| Terminal-Attach | `opencode --session` | `claude --resume` | Würde den Permission-Fluss umgehen → aus |
| Readiness | Integrationen/MCP | Sidecar meldet Auth vorhanden (nicht gültig) | – |
| Containment | Docker-Freeze des OpenCode-Containers | Sidecar im Container analog | Erst nach Phase 3 prüfen |

**Git-Schutz im Sidecar (Phase 2):** Mehrschichtig, ehrlich als
Schutz gegen Versehen, nicht gegen einen absichtlich ausweichenden Agenten:
`PreToolUse`-Hook verweigert Bash-Kommandos mit `git push`, `git checkout`/
`switch` auf fremde Branches, `git branch` mit Änderungen, `git update-ref`
und `git symbolic-ref` mit Argumenten. **Umgesetzt ist nur diese lexikalische
Prüfung:** `git reset` wird nicht geprüft, und die ursprünglich geplanten
`core.hooksPath`-Hooks (`pre-push`, `reference-transaction`) fehlen.
Harte Durchsetzung bleibt Aufgabe des Containments (keine
Push-Credentials in der Laufzeit).

**Arbeitsverzeichnis:** `cwd` = Worktree, keine `additionalDirectories`;
`canUseTool` weist Datei-Tools mit Pfaden außerhalb des kanonisierten
Worktrees ab, bevor überhaupt eine Frage an den Runner geht.

## 6. Einfluss auf GUI und Android

- Beide rendern weiter das Archivschema; **keine Änderung am Datenformat
  nötig**, wenn der Claude-Client in dieses Schema projiziert.
- Abbildung: Assistant-Text → `text`; Thinking → `reasoning`; Tool-Aufrufe
  der bekannten Tools (`Read→read`, `Write→write`, `Edit→edit`,
  `Bash→bash`, `Glob→glob`, `Grep→grep`, `WebFetch→webfetch`,
  `WebSearch→websearch`, `Task→task`; umgesetzt ohne `TodoWrite` und
  `AskUserQuestion`, die als Klartext erscheinen) mit umbenannten Input-Feldern
  (`file_path→filePath`, `old_string→oldString` …), soweit
  `TOOL_INPUT_FIELDS` sie kennt.
- **Alles andere** (unbekannte Tools inkl. `mcp__*`, zusätzliche Input-Felder,
  Systemmeldungen, Kosten/Usage-Felder ohne Spalte, Subagent-Verläufe) wird
  als `text`-Part mit vorangestelltem Klartext-Kopf
  (`[claude-code:<typ>]` + JSON) übertragen. **Nichts wird verworfen oder
  versteckt** (AGENTS.md: „Im Zweifel als Plaintext anzeigen").
- Die GUI erkennt das Backend über die Runner-Capability
  `agent-backend-claude-code-v1` (`factory_protocol::AGENT_BACKEND_CLAUDE_CODE_CAPABILITY`)
  im Snapshot; keine neue DB-Spalte.

### 6.1 Umsetzungsstand Phase 4

- **Sessions:** GUI und Android zeigen Claude-Code-Sessions ohne Änderung an,
  weil der Sidecar ins Archivschema projiziert und der Runner jede
  Archivseite mit `NativeArchiveMessage::from_wire` prüft (nicht abbildbare
  Nachrichten als Klartext). Fragen und Permissions laufen über das
  bestehende `ExternalQuestion`-Format.
- **GUI-Kennzeichnung** (`crates/factory-gui/src/agent_backend.rs`): In der
  Infrastrukturansicht zeigen Runner-Status, Version und Instanzknoten
  „Claude Code“ statt „OpenCode“. Die übersetzten Texte bleiben unverändert;
  nur der Produktname wird ersetzt, damit die Übersetzungskataloge stabil
  bleiben.
- **Bewusst offen (GUI):** Gesprächs- und Dialogtexte wie „OpenCode
  arbeitet“, „OpenCode-Anfrage“, „Weitere OpenCode-Aktionen“ oder
  Fehlermeldungen nennen weiter OpenCode, auch bei Claude-Code-Sessions.
  Die Gesprächsansicht kennt den ausführenden Runner nicht direkt; eine
  Umstellung bräuchte die Runner-Zuordnung pro Session.
- **Android (nur dokumentiert, nicht umgesetzt):** Gleicher Stand wie die
  GUI vor Phase 4. `Infrastructure.java` zeigt „OpenCode: …“ auch für
  Claude-Code-Runner (die Version erscheint als `claude-code/<sdk>`);
  `OpenCodeTranscript`, `OpenCodeQuestion` und `strings.xml` nennen OpenCode.
  Für Parität: in `Infrastructure.java` die Capability
  `agent-backend-claude-code-v1` aus `runner.capabilities` lesen (wie
  `ProjectSync.java` es für andere Capabilities tut) und den Präfix ersetzen.
  Transkripte, Fragen und Permissions funktionieren bereits.

## 7. Offene Entscheidungen (vor Phase 1 zu bestätigen)

- **E1 Neutrales Format:** Empfehlung: bestehendes Archiv-/Fragenschema als
  neutrales Wire-Format plus Klartext-Fallback (keine Migration, GUI/Android
  unverändert). Alternative: neues eigenes Schema mit Factory-Migration,
  neuem Speicher und neuen Renderern in GUI und Android – deutlich größer und
  schlechter rebasebar.
- **E2 Modellzugang für Claude Code:** Das Factory-Gateway hat
  `/v1/model-gateway/{access}/messages`; Claude Code ruft `{BASE}/v1/messages`
  (und ggf. `count_tokens`) mit eigenen `anthropic-beta`-Headern auf, das
  Gateway setzt `anthropic-version` fest. Empfehlung: Phase 2/3 mit direkter
  Authentifizierung des Sidecars (`ANTHROPIC_API_KEY` oder Claude-Login in
  privatem `CLAUDE_CONFIG_DIR`; **nach der Umsetzung geändert:** der Login des
  installierten Claude Code, siehe §9.6), Gateway-Anbindung als spätere, eigene Phase
  mit factoryd-Änderung.
- **E3 Lizenz des SDK** (Abschnitt 2): Freigabe, dass der Sidecar als
  separates, nicht vendortes Node-Projekt im Fork liegt.
- **E4 Enum statt `dyn`-Trait** (Abschnitt 3.3).

## 8. Phasenplan und Risiken

| Phase | Inhalt | Upstream-Eingriffe (erwartet) |
| --- | --- | --- |
| 1 | Crate `factory-agent-backend` (Typen, Trait/Enum, OpenCode-Wrapper); Runner nutzt `Backend` statt `OpenCodeClient` | `Cargo.toml` (Member), `factory-runner/Cargo.toml`, Konstruktion und Typ in `agent.rs`, `questions.rs`, `compaction.rs`, `archive.rs`, `attach.rs`, `local_mcp.rs`, `recovery.rs`, `presence.rs`, `input_*.rs`, `draft_reset.rs`, `direct_cleanup.rs`, `containment.rs`; Feldzugriffe auf Session-JSON in `agent.rs` |
| 2 | `backends/claude-code/` (TypeScript, Sidecar, README) | keine |
| 3 | `sidecar.rs` im neuen Crate; `--agent-backend`, `--claude-sidecar`, Capability-Meldung | `factory-runner/src/main.rs` (Args, Capabilities) |
| 4 | GUI-Beschriftung je Backend; Android-Paritätsliste | wenige Stellen in `factory-gui/src/conversation.rs`, `model.rs` |
| 5 | Smoke-Test mit Mock-Modell; Abschlussbericht | keine |

Risiken:

- **R1 Phase-1-Diff in `agent.rs`:** 1923 Zeilen mit vielen direkten
  JSON-Feldzugriffen auf Session-Objekte. Mitigation: Signaturen der
  Backend-Methoden an die heutigen Client-Methoden anlehnen, sodass Aufrufe
  meist nur den Empfängertyp wechseln; Feldzugriffe gebündelt durch
  `SessionInfo` ersetzen. Bestehende Runner-Tests (Fake-OpenCode über axum)
  müssen unverändert grün bleiben.
- **R2 Archivvalidierung:** Projektion muss `from_wire` bestehen; jede
  Abweichung bricht den Archiv-Upload und damit den Auftragsabschluss.
  Mitigation: Unit-Tests der Projektion gegen `NativeArchiveMessage::from_wire`
  im neuen Crate; Fallback immer `text`.
- **R3 Modellrouting:** Der Server weist Aufträge mit beliebigem Modell
  (`profile.provider_id/model_id`) zu. Ein Claude-Runner muss
  Nicht-Anthropic-Modelle mit konkretem Fehler ablehnen. Saubere Lösung
  (Capability-basiertes Routing nach Modell) erfordert factoryd-Änderung;
  zunächst Betrieb mit dediziertem Runner/Projekt.
- **R4 `OpenCodeStatus` im Runner-Report:** Das Protokollfeld heißt
  `opencode`. Für den Claude-Runner wird dort der Sidecar-Status gemeldet;
  ein eigenes optionales Feld wäre eine Protokolländerung (später).
- **R5 Idempotenz:** SDK-seitige Deduplizierung von Prompts ist nicht
  dokumentiert; der Sidecar muss Prompt-IDs selbst journalisieren.
  Ob `sessionId` bei Wiederholung eine vorhandene Session sauber ablehnt,
  ist ungeprüft.
- **R6 Rollen-Umfang:** Directs, MCP, Skills, Compaction, Kind-Sessions sind
  zunächst nicht verfügbar; der Runner meldet die zugehörigen Capabilities
  nicht, sodass die Factory solche Aufträge nicht zuweist.
- **R7 Lizenz** (E3).
- **R8 Smoke-Test ohne echtes Modell:** Ein Modell-Dummy muss das
  Anthropic-Messages-Streaming-Protokoll so weit nachbilden, dass das
  Claude-Code-Binary einen Tool-Aufruf auslöst; Aufwand und Stabilität sind
  ungeprüft. Fallback: Mock auf Ebene der SDK-Query im Sidecar.

## 9. Abschlussbericht (Phasen 0–5)

### 9.1 Ergebnis

- `--agent-backend claude-code --claude-sidecar backends/claude-code` lässt
  den Runner Agenten über den Claude-Code-Sidecar ausführen. Ohne die Option
  bleibt OpenCode der Standard, und dafür ist kein Codepfad verändert: Alle
  OpenCode-Aufrufe laufen über `Backend::OpenCode` mit unverändertem
  Verhalten.
- Smoke-Test: `cargo test -p factory-agent-backend --test claude_code_smoke`
  (unter 1 s; ohne Modell, Netz und Datenbank). Er startet den echten
  Sidecar-Server mit geskriptetem Modell (`backends/claude-code/test/mock-sidecar.ts`)
  und spielt über den Rust-Client durch: Session anlegen (inkl. Ablehnung
  eines Nicht-Anthropic-Modells und Idempotenz), Prompt, Baseline-Freigabe
  für Bash, Permission-Anfrage für WebFetch (abgewiesene und gültige
  Antwort), verweigertes `git push`, `factory_handoff`, Abschluss mit
  `finish: "stop"`, Archivseiten im Schema, Excerpt, Archivieren, Löschen.
  Fehlen Node.js oder `node_modules`, meldet er `SKIP` und besteht.

### 9.2 Geänderte Upstream-Dateien

Neu (konfliktfrei beim Rebase): `backends/claude-code/**`,
`crates/factory-agent-backend/**`, `crates/factory-runner/src/claude_sidecar.rs`,
`crates/factory-gui/src/agent_backend.rs`, `prompts/shared/claude-code-tools.md`,
`docs/agent-backends.md`.

Geändert:

| Datei | Änderung |
| --- | --- |
| `Cargo.lock` | neues Crate |
| `crates/factory-opencode/src/lib.rs`, `excerpt.rs` | Excerpt-Helfer `pub` (4 Zeilen) |
| `crates/factory-protocol/src/lib.rs` | Konstante `AGENT_BACKEND_CLAUDE_CODE_CAPABILITY` |
| `crates/factory-runner/Cargo.toml` | Abhängigkeit `factory-agent-backend` |
| `crates/factory-runner/src/main.rs` | Modul, drei CLI-Optionen, Sidecar-Start/-Überwachung, Capability-Anpassung |
| `crates/factory-runner/src/compaction.rs` | `Rejected` ohne Compaction-Capability |
| `crates/factory-runner/src/agent.rs` | zusätzlich: Handoff-Regel auch für Claude Code; `Unsupported`/`Rejected` → `Failed` |
| `crates/factory-runner/src/{agent,archive,attach,containment,direct_cleanup,draft_reset,input_files,input_purges,local_mcp,presence,questions,recovery,setup}.rs` | `OpenCodeClient` → `Backend` plus Trait-Import (mechanisch); in `agent.rs`, `questions.rs`, `compaction.rs` zusätzlich drei Felder in Test-Initialisierern von `Args` |
| `crates/factory-gui/src/main.rs`, `infrastructure.rs` | Modul und Backend-Name in der Infrastrukturansicht |

Nicht geändert: `managed_opencode.rs`, Factory-Server, Datenbank,
`.github/workflows/release.yml`, bestehende Prompts, Android.

### 9.3 Review durch Fable und Korrekturen

Das Review des gesamten Branches (Modell Fable) fand keine
Verhaltensänderung für OpenCode. Behoben:

- Sidecar-Port: Port 0 nutzt beim Neustart den zuletzt vergebenen Port
  (`claude-code-<id>/port`), damit journalisierte Ausführungen ihren
  Endpunkt behalten. Belegt ein alter Sidecar den Port noch, scheitert der
  Start sichtbar, statt einen zweiten Sidecar zu starten.
- `factory_handoff`-Regel wird auch für Claude-Code-Runner gesetzt (vorher
  nur bei verwaltetem OpenCode, das Tool fehlte also).
- Verwaister Sidecar: Der Runner hält stdin offen; der Sidecar beendet sich
  bei EOF (`--exit-on-stdin-eof`), auch nach SIGKILL des Runners.
- Ältere Inbox-Prompts: Ein Neustart übernimmt die ganze Inbox; ein
  synchroner Startfehler läuft in die Wiederholung mit Fehlermeldung.
- Formular-Payload enthält in der Liste kein `state` mehr (der Runner
  vergleicht Detail ohne `state` mit der Liste).
- Nicht-Anthropic-Modell und fehlende Fähigkeiten enden als `Failed` statt
  endlos `Unknown` (`factory_agent_backend::Rejected`/`Unsupported`).
- Glob-Muster mit absolutem Pfad, `~` oder `..` werden verweigert.
- Prompt-Fingerprint ist ein SHA-256 statt der Payload samt Bildern.
- `started` wird sofort gespeichert; Doku-Abweichungen korrigiert.

Offen gelassen (vom echten CLI-Verhalten abhängig, nicht ohne Modelllauf
belastbar zu beheben): Unbekannte interne Tools (z. B. BashOutput,
KillShell) landen als Permission-Anfrage beim Nutzer; Git-Guard mit
Fehlalarmen bei `git` außerhalb der Kommandoposition (z. B.
`grep "git push"`); ein Interrupt ohne `result` endet als `failed` statt
`interrupted`; ein während eines Turns angenommener Prompt könnte mit dem
`result` des laufenden Turns abgeschlossen werden (heute nicht erreichbar,
weil die Queue-Capability fehlt); `--claude-sidecar` ohne
`--agent-backend claude-code` wird ignoriert; der Sidecar liest
`prompts/` relativ und läuft daher nur innerhalb des Repository-Baums.

### 9.4 Verifiziert

- `cargo check --workspace --all-targets` (GUI mit lokal bereitgestelltem
  `cmake`), gezielte Runner-Tests ohne `project_sync` (Test-DB), Tests von
  `factory-agent-backend`, GUI-Tests `agent_backend::`/`infrastructure::`.
- Sidecar: `tsc --noEmit`, `npm test` (9 Tests), Smoke-Test oben.
- Echter Runner-Start mit `--agent-backend claude-code`: Sidecar startet,
  Registrierung `0600`, Verzeichnisse `0700`, Status „bereit“, Sidecar endet
  mit dem Runner (SIGTERM und SIGKILL), zweiter Start nutzt denselben Port.

### 9.5 Nicht verifiziert und bekannte Lücken

- **Kein Lauf mit echtem Claude-Code-Binary und Modell.** Offen sind
  insbesondere: ob die Hook-Entscheidung `ask` bei Tools, die Claude Code
  sonst selbst erlaubt, `canUseTool` auslöst; das Verhalten des angehängten
  Systemprompts; Resume nach Sidecar-Neustart mit echtem Transkript.
- **Kein Ende-zu-Ende-Lauf mit factoryd** (Intent → Runner → Sidecar → GUI).
- **Sicherheit:** Die Baseline erlaubt `bash` mit `*`, wie bisher bei
  OpenCode. Bash ist nicht auf den Worktree beschränkt, der Git-Schutz ist
  lexikalisch. `--containment` ist mit dem Claude-Backend nicht kombinierbar,
  der Agent läuft also ohne Docker-Isolation. Datei-Tools bleiben unabhängig
  von Regeln auf den Worktree beschränkt.
- **Funktionsumfang:** keine Prompt-Warteschlange/Steering-Capability, keine
  manuelle Compaction, kein MCP aus der Factory, keine Repo-/Factory-Skills,
  kein Terminal-Attach, keine Direct-Tools; die Handoff-Verarbeitung
  ohne verwaltetes OpenCode ist auf Factory-Seite nicht Ende-zu-Ende geprüft; nur Anthropic-Modelle mit
  direkter Authentifizierung (E2, kein Factory-Gateway).
- **GUI:** Gesprächs- und Dialogtexte nennen weiter OpenCode (§6.1).
  **Android:** Parität nur dokumentiert (§6.1).
- **Lizenz:** Das SDK ist proprietär und wird nicht mitgeliefert; vor jeder
  Weitergabe von Paketen mit SDK klären.

### 9.6 Änderung: installiertes Claude Code mit eigenem Login

Damit das Claude-Abo wie bei T3 Code oder Zed genutzt wird, startet der
Sidecar nicht mehr die im SDK mitgelieferte Binary mit privatem
`CLAUDE_CONFIG_DIR`. Er sucht `claude` im `PATH` (oder `--claude`), nutzt
den Login, den der Nutzer mit `claude auth login` gemacht hat, und meldet
dessen Version in `/v1/info` (`claude_version`). Fehlt die CLI, bricht er
mit einer Anleitung ab. Tokens wie `CLAUDE_CODE_OAUTH_TOKEN` und
`ANTHROPIC_AUTH_TOKEN` reicht er nicht mehr weiter. Rechtliche Einordnung im
Sidecar-README. Geprüft: Start mit Claude Code 2.1.339, `/v1/info`; kein
Modellaufruf.

### 9.7 Erster Lauf mit echtem Claude Code (Abo)

Manuell gegen den Sidecar (ohne Runner-Baseline, alle Tools fragen), Claude
Code 2.1.339 mit claude.ai-Login: Write, Read und `factory_handoff` kamen
als Permission-Anfragen an und liefen nach Freigabe; `outcome: succeeded`,
letzte Assistant-Nachricht mit `finish: "stop"`, Datei korrekt angelegt.
Damit ist bestätigt, dass die Hook-Entscheidung `ask` auch bei Tools, die
Claude Code sonst selbst erlaubt, beim Runner ankommt. Claude lädt das
Handoff-Tool vorher über das interne `ToolSearch`; es erscheint im
Transkript als Klartext und ist jetzt Teil der Baseline (`toolsearch`),
damit Handoffs nicht auf eine Freigabe warten.

### 9.8 Modellanbieter „Claude Code (Abo)“

Intents brauchen einen Anbieter und ein Modell aus dem Factory-Katalog. Dafür
gibt es den schlüssellosen Zugang `claude-code`
(`factory_protocol::models::CLAUDE_CODE_ACCESS`) mit den festen Modellen
`sonnet`, `fable`, `opus` und `haiku`. Claude Code löst diese Aliase selbst
auf. Ein bereits angelegter Zugang behält seine Modellliste; neue Modelle
erscheinen erst nach Löschen und erneutem Hinzufügen.
Hinzufügen in der GUI unter Einstellungen → Modelle → „Claude Code (Abo)“
(Endpunkt `POST /v1/model-settings/claude-code`, Admin wie bei OpenCode
Free). Die Factory speichert keinen Schlüssel; der Status ist `ready`, sobald
der Zugang angelegt ist. Ob Claude Code auf dem Runner angemeldet ist, weiß
nur der Runner.

- Neue Logik in `factoryd/src/model_gateway/claude_code.rs`; kleine Eingriffe
  in `model_gateway.rs` (Status), `lib.rs` (Route), `store/models.rs`
  (Validierung, Schutz vor Änderung über das normale Speichern),
  `factory-gui/src/model_settings.rs` und `locales/messages.json`.
- Der Zugang erscheint nicht im Katalog des Modell-Gateways
  (`/v1/model-gateway/catalog`), verwaltete OpenCode-Runner konfigurieren ihn
  also nicht.
- Die Factory weist Intents nicht gezielt Runnern mit
  `agent-backend-claude-code-v1` zu (die Runner-Capabilities liegen nur im
  Speicher, der Scheduler arbeitet in Datenbank-Transaktionen). Stattdessen
  lehnt ein OpenCode-Runner `claude-code`-Modelle beim Anlegen der Session
  mit einer klaren Meldung ab (`Backend::create_session`), so wie der
  Claude-Runner andere Anbieter ablehnt. Weil die Factory einen gescheiterten
  Titel-Auftrag alle 15 Sekunden wiederholt, bliebe ein falsch zugeordneter
  Intent sonst in `backlog` stehen. Deshalb prüft factoryd beim Absenden
  (`/v1/tasks/submit` und `/v1/tasks/submit-with-model`, neue Datei
  `factoryd/src/backend_match.rs`): Ist ein Runner ausdrücklich gewählt und
  online, müssen alle Rollenmodelle des Intents zu seinem Backend passen,
  sonst antwortet die Factory mit 400 und einer klaren Meldung. Bei „Auto“
  greift nur die Ablehnung im Runner.
- Factory-Merger: siehe §9.10.
- Android: Der Zugang lässt sich dort nicht anlegen (nur in der Desktop-GUI).
  Wählt ein Android-Client ein Modell aus „Claude Code (Abo)“ für einen
  OpenCode-Runner, bekommt er beim Absenden dieselbe 400-Meldung.
- Geprüft: `cargo check --workspace --all-targets`, GUI-Tests
  `model_settings`, Sidecar-Test `only_anthropic…`. Der neue factoryd-Test
  `claude_code_access_is_keyless_and_stays_out_of_the_opencode_catalog` braucht
  `TEST_DATABASE_URL` und wurde nur kompiliert, nicht ausgeführt.

### 9.9 Erster Intent über die Factory mit Claude Code (Abo)

Lokal mit factoryd, einem Runner mit `--agent-backend claude-code` und dem
Zugang „Claude Code (Abo)“, alles über die Factory-API wie in der GUI. Ein
Projekt auf einem lokalen Test-Repo; Intent „Lege die Datei hello.txt an“,
Implementierer `haiku`, alle anderen Rollen über das Standardmodell `sonnet`.

- Durchgelaufen: Arbeitsbereich vorbereiten, Titel (Orchestrator, nur
  lesend), Implementierung mit Handoff, Review (`approve`), Merger
  (auf dem Runner, ohne Konflikt), Memorizer. Ergebnis
  `target_main_confirmed`; der Commit mit `hello.txt` liegt im Git-Stand der
  Factory.
- Gefundener Fehler, behoben: Das echte Agent SDK liest den ersten Prompt
  schon innerhalb von `query()`. Der Eingabe-Generator des Sidecars griff
  dabei auf eine noch nicht zugewiesene Variable zu, warf, und Claude Code
  bekam eine geschlossene Eingabe („Operation aborted“). Neuer Test in
  `test/sidecar.test.ts` stellt dieses Verhalten nach. Der Sidecar schreibt
  jetzt stderr von Claude Code und den Fehler eines abgebrochenen Laufs ins
  Runner-Log.
- Nicht geprüft: Übernahme in das lokale Repository (erledigt sonst die GUI),
  der Factory-eigene Merger bei Konflikten, OpenCode- und Claude-Runner
  nebeneinander, Neustart während einer laufenden Session.

### 9.10 Factory-Merger mit Claude Code

Der Projekt-Merger läuft auf der Factory selbst. Mit
`factoryd --claude-sidecar backends/claude-code` startet factoryd einen
eigenen Sidecar (Laufzeitdateien in `<database>.claude-code/`). Ist das
Merger-Modell aus „Claude Code (Abo)“, nutzt der Merger diesen Sidecar,
sonst wie bisher das Factory-eigene OpenCode. Ohne die Option scheitern
solche Merger-Läufe mit einem Hinweis im factoryd-Log und werden
automatisch wiederholt. Auf dem Rechner mit factoryd muss Claude Code
installiert und angemeldet sein.

- Startlogik des Sidecars gemeinsam für Runner und factoryd:
  `factory-agent-backend/src/launch.rs` (aus dem Runner verschoben).
- Upstream-Eingriffe: `factoryd/src/main.rs` (Option, Start), 
  `factory_merger.rs` (Typ `Backend` statt `OpenCodeClient`, Auswahl je
  Modell, `opencode.json` nur für OpenCode), `factoryd/Cargo.toml`. Neue
  Datei `factoryd/src/claude_sidecar.rs`.
- Der Sidecar meldet jetzt `time.idle` einer Session; daran erkennt der
  Merger das Turn-Ende.
- Geprüft: die 7 bestehenden Merger-Tests (`cargo test -p factoryd --bin
  factoryd factory_merger`), Sidecar-Tests, `cargo check --workspace
  --all-targets`. Lokal mit echtem Claude Code: Prompt im Merger-Tab
  (`/v1/projects/{id}/merger/prompt`) mit `sonnet` aus dem Abo; der Merger
  hat committet, der Commit wurde an die Factory übergeben.
- Nicht geprüft: Konfliktauflösung zwischen zwei echten Intents, Neustart
  von factoryd während eines laufenden Merger-Turns, ein abgestürzter
  Factory-Sidecar (wird nicht neu gestartet).

### 9.11 Gesamttest lokal (beide Backends)

factoryd mit `--claude-sidecar`, ein Claude-Runner und ein OpenCode-Runner
gleichzeitig (`FACTORY_LOCAL_STATE=/Users/Shared/yoloforge-local`, weil
`~/.opencode` existiert), alles über die Factory-API.

| Test | Ergebnis |
|---|---|
| Claude-Modell auf OpenCode-Runner und umgekehrt | sofort 400 mit klarer Meldung |
| Claude-Intent parallel zum OpenCode-Projekt | `target_main_confirmed` |
| OpenCode-Projekt mit OpenCode Free | Session, Prompt und Fehlerrückmeldung korrekt; Anbieter meldet „Free usage limit reached“ (429), daher kein vollständiger Lauf |
| Runner-Neustart während `sleep 90` | Turn als gescheitert gemeldet, Orchestrator setzt in derselben Claude-Session fort (`resume`), `target_main_confirmed` |
| Zwei Intents ändern dieselbe Zeile | Factory-Merger löst den Konflikt mit Claude (`sonnet`) im Factory-Sidecar, Merge-Commit mit beiden Eltern |
| Prompt im Merger-Tab | siehe §9.10 |

Nicht geprüft: ein vollständiger OpenCode-Lauf (Limit des kostenlosen
Anbieters), Android, Abstürze des Factory-Sidecars.

### 9.12 Zweites Review durch Fable und Korrekturen

Kein kritischer Fund. Behoben:

- Ein Prompt, der während eines laufenden Turns ankam, wurde in denselben
  Query geschoben; `time.idle` des ersten Turns deckte ihn dann schon ab.
  Jetzt bekommt jeder Query genau einen Prompt (das SDK liest seine Eingabe
  sofort); weitere warten in der Inbox und laufen danach als eigene Turns
  (Sidecar-Tests mit drei Prompts und mit Interrupt).
- Scheitert der Start eines Queries, nachdem das SDK den ersten Prompt schon
  gelesen hat, wird der Turn als gescheitert gemeldet statt still verworfen.
- factoryd bricht nicht mehr ab, wenn sein Claude-Sidecar nicht startet, und
  vergibt ihm bei jedem Start einen neuen Port (der Merger hält keinen
  Endpunkt im Journal fest).
- Prüfung beim Absenden: auch die Merger-Rolle (runner-seitiger
  Merge-Retry), die Umwandlung einer Direct-Session in einen Intent und
  erneutes Absenden ohne Runner-Angabe (gespeicherter Runner des Intents).
  Entwürfe werden nicht geprüft. Die Supervisor-Rolle läuft auf der Factory
  und bleibt ungeprüft.
- `launch.rs` startet den Sidecar mit leerer Umgebung plus Allowlist
  (abgestimmt mit `PASS_THROUGH` in `main.ts`, Unit-Test).
- Sidecar: Warnung, wenn `ANTHROPIC_API_KEY` gesetzt ist (dann rechnet
  Claude Code über die API ab); `FACTORY_CLAUDE_BIN`; nur reguläre Dateien
  gelten als `claude`.
- Bewusst nicht verschoben: `intent_models`/`requested_runner` bleiben in
  `store/models.rs` und der Test in `model_gateway.rs`, weil sie private
  Helfer dieser Dateien nutzen; eine neue Datei bräuchte dort zusätzliche
  `pub`-Änderungen und wäre kein kleinerer Upstream-Eingriff.

Abschließendes Review durch Fable (nach den Korrekturen oben). Behoben:

- Mehrere wartende Prompts landeten trotzdem im selben Query (siehe oben,
  jetzt ein Prompt pro Query).
- Ein Interrupt verwirft wartende Prompts (im Transcript als „nicht
  ausgeführt“ vermerkt) und meldet `outcome = interrupted`, auch zwischen
  zwei Turns. Sonst lief nach einer Pause des Runners der nächste Prompt los.
- Erneutes Absenden über `/v1/tasks/submit` prüft das gespeicherte
  Implementierer-Modell des Intents statt des Projekt-Standards.
- Läuft der Claude-Sidecar der Factory nicht, nennt der Merger-Fortschritt
  die Ursache statt einer allgemeinen Meldung.
- Veralteter Neustart-Timer startet keinen leeren Query mehr;
  Startfehler-Zähler wird nach erfolgreichem Start zurückgesetzt.
- Allowlist ergänzt: Proxy-Variablen (auch kleingeschrieben), `SSL_CERT_DIR`,
  `LC_CTYPE`/`LC_MESSAGES`, `XDG_*`, Bedrock-/Vertex-Zugangsdaten des Nutzers.
- Fehler bei der Prüfung beim Absenden werden geloggt statt still
  übersprungen.

Bekannte Einschränkungen (nicht behoben):

- „Steer“ wirkt bei Claude Code erst nach dem laufenden Turn, nicht vor dem
  nächsten Modellaufruf wie bei OpenCode. Nichts bleibt hängen (die Session
  bleibt aktiv, solange die Inbox nicht leer ist).
- Beendet Claude Code einen Query nach dem Ergebnis nicht (z. B. wegen
  Hintergrund-Tasks), warten weitere Prompts ohne Timeout; die Session bleibt
  sichtbar aktiv.
- Der Claude-Sidecar von factoryd wird nach einem Absturz nicht neu
  gestartet; factoryd wartet beim Start bis zu 30 s auf ihn.
- Die Umwandlung einer Direct-Session in einen Intent ohne Runner-Angabe wird
  beim Absenden nicht geprüft; dann greift die Ablehnung im Runner.
- Windows: nicht getestet; `childEnv()` reicht Windows-Variablen nicht an
  `claude` weiter.

### 9.13 Rebase auf Upstream und Abgrenzung zu „Claude Agent (OpenCode)“

Upstream hat inzwischen einen eigenen Claude-Weg: den Anbieter
„Claude Agent (OpenCode)“ (`claude-agent`). Er nutzt die native
Claude-Integration von OpenCode im verwalteten OpenCode des Runners. Nach dem
Rebase stehen beide Anbieter nebeneinander:

| | Claude Agent (OpenCode), Upstream | Claude Code (Abo), dieser Branch |
|---|---|---|
| Ausführung | OpenCode-Runner mit OpenCode-Claude-Integration | Runner mit `--agent-backend claude-code` (Sidecar mit Claude Agent SDK) |
| Login | `claude`-Login im verwalteten OpenCode | vorhandenes `claude`-Login des Nutzers |
| Factory-Merger | nicht erlaubt | läuft über den Claude-Sidecar der Factory |
| Factory-Standardmodell | nicht erlaubt (muss ein Gateway-Zugang sein) | erlaubt |

Lokaler Test des Upstream-Wegs auf macOS mit Claude-Abo:

- Der verwaltete OpenCode läuft mit isoliertem `HOME`. `claude` findet dort
  den macOS-Schlüsselbund-Eintrag des Logins nicht und meldet
  `loggedIn: false`, auch nach einem Login mit `CLAUDE_CONFIG_DIR`.
  Gegenprobe: `HOME=<anderes Verzeichnis> claude auth status`.
- Scheitert dabei der Titel-Auftrag eines Intents, wird er ohne Ende erneut
  versucht.
- Ohne Gateway-Zugang (z. B. OpenCode Free) als Factory-Standard lässt sich
  kein Intent anlegen.

Deshalb bleibt „Claude Code (Abo)“ als eigener Anbieter erhalten.

Anpassungen beim Rebase:

- `Backend::session_log_is_empty` für die Prüfung des Runners auf leere
  Sessions. Der Sidecar schreibt jeden gelesenen Prompt vor dem Start ins
  Transcript, deshalb reicht dort die bestehende Prüfung von Nachrichten und
  Inbox.
- Der `archive_safe`-Test nutzt einen Inhaltsteil, den das generische
  Tool-Archiv von Upstream weiterhin nicht abbilden kann.
- Das Anbieter-Menü hat jetzt 11 Einträge. egui begrenzt ein neues Popup auf
  `default_area_size` (400 px) und behält diese Höhe danach bei. Das Menü hebt
  diese Grenze nur für sich selbst an.

Geprüft nach dem Rebase:

- `cargo check --workspace --all-targets`
- Gezielte Tests: `factory-agent-backend`, `factory-protocol`, `factory-gui`
  (alle), factoryd `backend_match`/`factory_merger`/`claude_agent`,
  factory-runner `claude_sidecar`/`claude_agent`, factory-opencode `claude`
- Sidecar: `npm test` (12/12), `npm run check`
- Rauchtest mit echtem Claude (Haiku, Abo) auf dem Claude-Runner. Die lokale
  Test-Datenbank wurde dabei von Upstream migriert.

Datenbank-Tests: `cargo test -p factoryd --no-fail-fast` lief gegen ein
temporäres PostgreSQL 16 auf dem Stand von `main` vom 9.12.

- Alle Integrationstests sind grün.
- Unit-Tests: 263 bestanden, 1 fehlgeschlagen. Der fehlgeschlagene Test
  `desktop_reads::tests::scoped_reads_bind_native_arrays_without_json_parameter_shredding`
  scheitert auf `main` genauso.
