# Gemeinsamer Intent-Zustandsvertrag

Generiert aus `shared/intent-states.tsv`. Android und Desktop verwenden
dieselben Zustandskennungen, Bezeichnungen und Aktionsregeln.
Freitext ist kein Eingang dieses Vertrags.

**Implementierungsstatus:** Gemeinsamer Vertrag für Factory/API, Runner,
Desktop-GUI und Android, durch Vertrags- und Ablaufprüfungen abgesichert.
Schema 91 trennt Factory-Integration von lokalen Kopien und Runner-Abgleichen.
Schema 92 unterscheidet wartende, startende, laufende und wiederhergestellte Reviews.

Schema 135 trennt konkrete Fehler, automatische Wiederholung und erforderliche Nutzeraktivität;
Desktop und Android teilen die Statusnamen, Farben und Tooltip-Beschreibungen.
Der konkrete Runner-Wiederanlaufschritt wird als typisierte Aktion übertragen;
Diagnosetexte bestimmen keinen Intent-Status.

Seit Schema 146 gibt es keine manuelle Pause/Fortsetzen-Aktion für einzelne Intents.
Der Scheduler löst bestehende manuelle Pausen automatisch auf; eingefrorene Container
werden vom zuständigen Runner aufgetaut. Projektpausen, interne Stopps bei Löschung
und technische Fehlerbehandlung bleiben erhalten.

Seit Schema 97 bleiben technisch abgeschlossene Intents in `Wartet auf Abnahme`,
bis ein Benutzer den Intent abnimmt. `accepted` erscheint als `Abgeschlossen` im Archiv.
Die Abnahme verändert weder das Git-Ergebnis noch die bisherige Session.
`draft` und `cancelled` werden nie im Overview angezeigt.

`done` bezeichnet einen früheren Abschluss; `waiting_acceptance` wartet nach einem
Review ohne Git-Übernahme auf die Abnahme.
`target_main_confirmed` bezeichnet aus Kompatibilitätsgründen den Git-Abschluss
im maßgeblichen Factory-Stand. Eine lokale Kopie oder ein Runner-Abgleich
ist dafür keine Voraussetzung und kann diesen Abschluss nicht zurückstufen.
Es werden ausschließlich die unten aufgeführten Statuskennungen akzeptiert.
Lokale Änderungen werden ausschließlich
nach ausdrücklichem Einreichen zur Factory übertragen.

Erforderliches koordiniertes Update: Factory/API (typed-intent-state-v5), Runner,
Desktop-GUI und Android. Alte Zustandsverträge werden ausdrücklich
abgewiesen; kein Freitext- oder Vollsnapshot-Fallback.

Pill-Status (einschließlich Rahmen und Statusicons): ready = grün, working = blau,
technical = wartend: zunächst blau, nach 1/5/15 Minuten gelb gemäß Vertrag;
Compaction-Abgleichen bleibt dauerhaft blau. user = lila, error = rot, inactive = grau.
Zeitbasis ist `state_changed_unix_ms`, nicht die letzte Aktualisierung.
Wiederholte Beobachtungen desselben Wartens setzen diese Zeit nicht zurück.
Warten zeigt eine ruhende Uhr, keine aktive Agentenarbeit. Farbwechsel erfolgen lokal.
UI-Akzente, Log-Level und native OpenCode-Inhalte sind davon unabhängig.

Die Intent-Kachel zeigt fünf Meilensteine: Eingereiht, Implementiert, Gereviewed,
Integriert und Abgenommen. Ist nach dem Review keine Git-Übernahme nötig, gilt
die Integrationsstufe als erledigt. Wartet ein Meilenstein auf eine Nutzeraktion,
ist sein Icon lila und animiert nicht.

| Kennung | Deutsch | English | Overview | Pill-Status | Gelb nach |
| --- | --- | --- | --- | --- | --- |
| `backlog` | Eingereiht | Queued | Orchestrator | technical | 15 min |
| `ready` | Bereit | Ready | Orchestrator | ready | — |
| `in_progress` | Implementieren | Implementing | Implementer | working | — |
| `review` | Wartet auf Review | Waiting for review | Validierung | technical | 15 min |
| `validating` | Review läuft | Review running | Validierung | working | — |
| `validation_queued` | Wartet auf Review | Waiting for review | Validierung | technical | 15 min |
| `validation_starting` | Reviewer wird gestartet | Starting Reviewer | Validierung | working | — |
| `validation_recovering` | Automatische Reparatur läuft | Automatic repair running | Validierung | working | — |
| `validation_needs_reply` | Antwort benötigt | Reply needed | Validierung | user | — |
| `validation_finalizing` | Review wird gespeichert | Saving review | Validierung | working | — |
| `rework_queued` | Wartet auf Implementer | Waiting for Implementer | Orchestrator | technical | 15 min |
| `done` | Abgeschlossen | Completed | Nicht im Overview | ready | — |
| `cancelled` | Abgebrochen | Cancelled | Nicht im Overview | inactive | — |
| `draft` | Entwurf | Draft | Nicht im Overview | inactive | — |
| `dispatch_preparing` | Orchestrator wird vorbereitet | Preparing Orchestrator | Orchestrator | working | — |
| `dispatching` | Analysiere Intent | Analyzing intent | Orchestrator | working | — |
| `dispatch_waiting` | Wartet auf Kapazität | Waiting for capacity | Orchestrator | technical | 15 min |
| `dispatch_retry` | Wiederholung geplant | Retry scheduled | Orchestrator | technical | 5 min |
| `dispatch_blocked` | Interner Fehler | Internal error | Orchestrator | error | — |
| `waiting_runner` | Wartet auf Runner | Waiting for Runner | Orchestrator | technical | 1 min |
| `waiting_source` | Wartet auf Synchronisierung | Waiting for synchronization | Orchestrator | technical | 5 min |
| `waiting_session` | Wartet auf Session | Waiting for session | Orchestrator | technical | 15 min |
| `waiting_release` | Wartet auf Release | Waiting for release | Orchestrator | technical | 15 min |
| `discussion_queued` | Diskussion eingereiht | Discussion queued | Orchestrator | technical | 15 min |
| `discussion_preparing` | Diskussion wird vorbereitet | Preparing discussion | Implementer | working | — |
| `discussion_running` | Diskussion läuft | Discussion running | Implementer | working | — |
| `discussion_needs_reply` | Antwort benötigt | Reply needed | Implementer | user | — |
| `discussion_needs_decision` | Entscheidung benötigt | Decision needed | Implementer | user | — |
| `discussion_waiting_runner` | Verbinde … | Connecting … | Implementer | technical | 1 min |
| `discussion_closed` | Diskussion abgeschlossen | Discussion closed | Nicht im Overview | ready | — |
| `implementation_queued` | Umsetzung eingereiht | Implementation queued | Orchestrator | technical | 15 min |
| `implementation_preparing` | Wird vorbereitet | Preparing | Implementer | working | — |
| `implementation_starting` | Wird gestartet | Starting | Implementer | working | — |
| `implementation_needs_reply` | Antwort benötigt | Reply needed | Implementer | user | — |
| `implementation_waiting_runner` | Verbinde … | Connecting … | Implementer | technical | 1 min |
| `execution_reconnecting` | Verbinde … | Connecting … | Implementer | technical | 1 min |
| `execution_restoring_session` | Automatische Reparatur läuft | Automatic repair running | Implementer | working | — |
| `execution_delivering_prompt` | Wird gestartet | Starting | Implementer | working | — |
| `execution_delivering_followup` | Wird gestartet | Starting | Implementer | working | — |
| `execution_waiting_capacity` | Wartet auf Kapazität | Waiting for capacity | Implementer | technical | 15 min |
| `execution_model_missing` | Modellproblem | Model problem | Implementer | error | — |
| `execution_model_mismatch` | Interner Fehler | Internal error | Implementer | error | — |
| `execution_waiting_session` | Interner Fehler | Internal error | Implementer | error | — |
| `execution_waiting_prompt_receipt` | Wartet auf OpenCode | Waiting for OpenCode | Implementer | technical | 1 min |
| `execution_waiting_runtime` | Wartet auf OpenCode | Waiting for OpenCode | Implementer | technical | 1 min |
| `manual_held` | Eingabe benötigt | Input needed | Implementer | user | — |
| `handoff_pending` | Übergabe läuft | Handoff running | Implementer | working | — |
| `handoff_blocked` | Interner Fehler | Internal error | Orchestrator | error | — |
| `snapshot_retry` | Ergebnis wird gespeichert | Saving result | Validierung | working | — |
| `validation_manual_queued` | Wartet auf Review | Waiting for review | Validierung | technical | 15 min |
| `validation_blocked` | Interner Fehler | Internal error | Validierung | error | — |
| `validation_exhausted` | Review wird fortgesetzt | Resuming review | Validierung | working | — |
| `integration_queued` | Wartet auf Integration | Waiting for integration | Validierung | technical | 5 min |
| `integration_retry` | Git Merge | Git Merge | Validierung | working | — |
| `integration_agent_merge` | Agent Merge | Agent Merge | Validierung | working | — |
| `integration_checkout_blocked` | Automatische Reparatur läuft | Automatic repair running | Validierung | working | — |
| `integration_checkout_resume` | Git Merge | Git Merge | Validierung | working | — |
| `target_main_pending` | Git Merge | Git Merge | Validierung | working | — |
| `target_main_confirmed` | Wartet auf Abnahme | Waiting for acceptance | Warten auf Abnahme | user | — |
| `waiting_acceptance` | Wartet auf Abnahme | Waiting for acceptance | Warten auf Abnahme | user | — |
| `accepted` | Abgeschlossen | Completed | Nicht im Overview | ready | — |
| `legacy_factory_confirmed` | Interner Fehler | Internal error | Validierung | error | — |
| `merger_exhausted` | Entscheidung benötigt | Decision needed | Validierung | user | — |
| `recovery_queued` | Wiederholung geplant | Retry scheduled | Orchestrator | technical | 5 min |
| `recovery_needs_reply` | Antwort benötigt | Reply needed | Orchestrator | user | — |
| `state_unresolved` | Interner Fehler | Internal error | Orchestrator | error | — |
| `token_limit` | Tokenlimit | Token limit | Orchestrator | error | — |
| `mcp_problem` | MCP Problem | MCP problem | Orchestrator | error | — |
| `model_problem` | Modellproblem | Model problem | Orchestrator | error | — |
| `runner_unavailable` | Runner nicht verfügbar | Runner unavailable | Orchestrator | error | — |
| `runner_incompatible` | Inkompatibler Runner | Incompatible Runner | Orchestrator | error | — |
| `source_unavailable` | Projektquelle nicht erreichbar | Project source unavailable | Orchestrator | error | — |
| `execution_mcp_problem` | MCP Problem | MCP problem | Implementer | error | — |
| `storage_full` | Speicher voll | Storage full | Implementer | error | — |
| `permission_denied` | Keine Rechte | Permission denied | Implementer | error | — |
| `file_missing` | Externe Datei fehlt | External file missing | Implementer | error | — |
| `git_failure` | Gitfehler | Git error | Implementer | error | — |
| `service_unavailable` | Dienst nicht verfügbar | Service unavailable | Implementer | error | — |
| `internal_failure` | Interner Fehler | Internal error | Implementer | error | — |
| `validation_model_problem` | Modellproblem | Model problem | Validierung | error | — |
| `validation_storage_full` | Speicher voll | Storage full | Validierung | error | — |
| `validation_permission_denied` | Keine Rechte | Permission denied | Validierung | error | — |
| `validation_git_failure` | Gitfehler | Git error | Validierung | error | — |
| `validation_service_unavailable` | Dienst nicht verfügbar | Service unavailable | Validierung | error | — |
| `waiting_capacity` | Wartet auf Implementer | Waiting for Implementer | Orchestrator | technical | 15 min |
| `waiting_worktree` | Wartet auf Worktree | Waiting for worktree | Implementer | technical | 15 min |
| `waiting_synchronization` | Wartet auf Synchronisierung | Waiting for synchronization | Orchestrator | technical | 5 min |
| `integration_model_problem` | Modellproblem | Model problem | Validierung | error | — |
| `integration_failure` | Interner Fehler | Internal error | Validierung | error | — |
| `integration_reconnecting` | Verbinde … | Connecting … | Validierung | technical | 1 min |
| `validation_token_limit` | Tokenlimit | Token limit | Validierung | error | — |
| `implementation_needs_approval` | Freigabe benötigt | Approval needed | Implementer | user | — |
| `discussion_needs_approval` | Freigabe benötigt | Approval needed | Implementer | user | — |
| `validation_needs_approval` | Freigabe benötigt | Approval needed | Validierung | user | — |
| `validation_mcp_problem` | MCP Problem | MCP problem | Validierung | error | — |
| `validation_waiting_worktree` | Wartet auf Worktree | Waiting for worktree | Validierung | technical | 15 min |
| `execution_waiting_turn` | Wartet auf Session | Waiting for session | Implementer | technical | 15 min |
| `validation_waiting_turn` | Wartet auf Session | Waiting for session | Validierung | technical | 15 min |
| `source_git_conflict` | Gitkonflikt | Git conflict | Orchestrator | error | — |
| `execution_compaction_queued` | Wartet auf Compaction | Waiting for compaction | Implementer | technical | 5 min |
| `execution_compacting` | Context wird komprimiert | Compacting context | Implementer | working | — |
| `execution_compaction_reconciling` | Compaction wird abgeglichen | Reconciling compaction | Implementer | technical | dauerhaft blau |
| `validation_compaction_queued` | Wartet auf Compaction | Waiting for compaction | Validierung | technical | 5 min |
| `validation_compacting` | Context wird komprimiert | Compacting context | Validierung | working | — |
| `validation_compaction_reconciling` | Compaction wird abgeglichen | Reconciling compaction | Validierung | technical | dauerhaft blau |
| `execution_pausing` | Pausieren | Pausing | Implementer | working | — |
| `execution_paused` | Wartet auf Fortsetzung | Waiting for resumption | Implementer | technical | 1 min |
| `execution_resuming` | Fortsetzen | Resuming | Implementer | working | — |
| `validation_pausing` | Pausieren | Pausing | Validierung | working | — |
| `validation_paused` | Wartet auf Fortsetzung | Waiting for resumption | Validierung | technical | 1 min |
| `validation_resuming` | Fortsetzen | Resuming | Validierung | working | — |
| `execution_control_failure` | Session-Steuerungsfehler | Session control error | Implementer | error | — |
| `validation_control_failure` | Session-Steuerungsfehler | Session control error | Validierung | error | — |
| `validation_file_missing` | Externe Datei fehlt | External file missing | Validierung | error | — |
| `validation_review_failed` | Review fehlgeschlagen | Review failed | Validierung | error | — |
