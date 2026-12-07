# Gemeinsamer Intent-Zustandsvertrag

Generiert aus `shared/intent-states.tsv`. Android und Desktop verwenden
dieselben Zustandskennungen, Bezeichnungen und Aktionsregeln.
Freitext ist kein Eingang dieses Vertrags.

**Implementierungsstatus:** Gemeinsamer Vertrag für Factory/API, Runner,
Desktop-GUI und Android, durch Vertrags- und Ablaufprüfungen abgesichert.
Schema 91 trennt Factory-Integration von lokalen Kopien und Runner-Abgleichen.
Schema 92 unterscheidet wartende, startende, laufende und wiederhergestellte Reviews.

Schema 94 überträgt den konkreten Runner-Wiederanlaufschritt als typisierte Aktion;
Diagnosetexte bestimmen keinen Intent-Status.

Seit Schema 97 bleiben technisch abgeschlossene Intents in `Warten auf Abnahme`,
bis ein Benutzer den Intent abnimmt. `accepted` erscheint als `Abgeschlossen` im Archiv.
Die Abnahme verändert weder das Git-Ergebnis noch die bisherige Session.
`draft` und `cancelled` werden nie im Overview angezeigt.

`done` bezeichnet einen früheren Abschluss; `waiting_acceptance` wartet nach einem
Review ohne Git-Übernahme auf die Abnahme.
`target_main_confirmed` bezeichnet aus Kompatibilitätsgründen den Git-Abschluss
im maßgeblichen Factory-Stand. Eine lokale Kopie oder ein Runner-Abgleich
ist dafür keine Voraussetzung und kann diesen Abschluss nicht zurückstufen.
`target_main_blocked` ist entfernt; alte Nachrichten werden als
`target_main_pending` gelesen. Lokale Änderungen werden ausschließlich
nach ausdrücklichem Einreichen zur Factory übertragen.

Erforderliches koordiniertes Update: Factory/API (Schema 97),
Desktop-GUI und Android. Alte Zustandsverträge werden ausdrücklich
abgewiesen; kein Freitext- oder Vollsnapshot-Fallback.

| Kennung | Deutsch | English | Overview |
| --- | --- | --- | --- |
| `backlog` | Eingereiht | Queued | Orchestrator |
| `ready` | Bereit | Ready | Orchestrator |
| `in_progress` | Implementieren | Implementing | Implementer |
| `blocked` | Blockiert | Blocked | Implementer |
| `review` | Wartet auf Review | Waiting for review | Validierung |
| `validating` | In Validierung | In validation | Validierung |
| `validation_queued` | Wartet auf Reviewer | Waiting for Reviewer | Validierung |
| `validation_starting` | Reviewer wird gestartet | Starting Reviewer | Validierung |
| `validation_recovering` | Reviewer wird wiederhergestellt | Recovering Reviewer | Validierung |
| `validation_needs_reply` | Reviewer benötigt Antwort | Reviewer needs a reply | Validierung |
| `validation_finalizing` | Review wird gespeichert | Saving review | Validierung |
| `rework_queued` | Nacharbeit hat Vorrang | Rework takes priority | Implementer |
| `done` | Abgeschlossen | Completed | Nicht im Overview |
| `cancelled` | Abgebrochen | Cancelled | Nicht im Overview |
| `draft` | Entwurf | Draft | Nicht im Overview |
| `dispatch_preparing` | Orchestrator wird vorbereitet | Preparing Orchestrator | Orchestrator |
| `dispatching` | Dispatching | Dispatching | Orchestrator |
| `dispatch_waiting` | Orchestrator wartet | Orchestrator waiting | Orchestrator |
| `dispatch_retry` | Wartet auf Wiederholung | Waiting to retry | Orchestrator |
| `dispatch_blocked` | Dispatching blockiert | Dispatching blocked | Orchestrator |
| `waiting_runner` | Wartet auf Runner | Waiting for Runner | Orchestrator |
| `waiting_source` | Warte auf freien Runner | Waiting for an available Runner | Orchestrator |
| `waiting_session` | Wartet auf Session | Waiting for session | Orchestrator |
| `discussion_queued` | Diskussion eingereiht | Discussion queued | Orchestrator |
| `discussion_preparing` | Diskussion wird vorbereitet | Preparing discussion | Implementer |
| `discussion_running` | Diskussion läuft | Discussion running | Implementer |
| `discussion_needs_reply` | Diskussion: Antwort benötigt | Discussion: reply needed | Implementer |
| `discussion_needs_decision` | Diskussion: Entscheidung benötigt | Discussion: decision needed | Implementer |
| `discussion_waiting_runner` | Wartet auf Runner-Rückmeldung | Waiting for Runner update | Implementer |
| `discussion_closed` | Diskussion abgeschlossen | Discussion closed | Nicht im Overview |
| `implementation_queued` | Umsetzung eingereiht | Implementation queued | Orchestrator |
| `implementation_preparing` | Wird vorbereitet | Preparing | Implementer |
| `implementation_starting` | Wird gestartet | Starting | Implementer |
| `implementation_needs_reply` | Antwort benötigt | Reply needed | Implementer |
| `implementation_waiting_runner` | Wartet auf Runner-Rückmeldung | Waiting for Runner update | Implementer |
| `execution_reconnecting` | Runner verbindet sich mit OpenCode | Runner reconnecting to OpenCode | Implementer |
| `execution_restoring_session` | OpenCode-Session wird neu angelegt | Recreating OpenCode session | Implementer |
| `execution_delivering_prompt` | Runner übermittelt Prompt an OpenCode | Runner delivering prompt to OpenCode | Implementer |
| `execution_delivering_followup` | Runner übermittelt Zwischenprompt | Runner delivering follow-up | Implementer |
| `execution_model_missing` | Modellzugang ist nicht vollständig konfiguriert | Model access configuration is incomplete | Implementer |
| `execution_model_mismatch` | Gespeicherte Modellzuordnung weicht vom Auftrag ab | Saved model assignment differs from command | Implementer |
| `execution_waiting_session` | OpenCode-Session fehlt | OpenCode session missing | Implementer |
| `execution_waiting_prompt_receipt` | Wartet auf Prompt-Annahme durch OpenCode | Waiting for OpenCode prompt admission | Implementer |
| `execution_waiting_runtime` | Wartet auf OpenCode-Laufzeitumgebung | Waiting for OpenCode runtime | Implementer |
| `manual_held` | Session wird manuell geführt | Session under manual control | Implementer |
| `handoff_pending` | Übergabe an Factory läuft | Handing over to Factory | Implementer |
| `handoff_blocked` | Übergabe blockiert | Handoff blocked | Implementer |
| `snapshot_retry` | Review-Snapshot wird erneut gesichert | Retrying review snapshot | Validierung |
| `validation_manual_queued` | Wartet auf Reviewer | Waiting for Reviewer | Validierung |
| `validation_blocked` | Validierung blockiert | Validation blocked | Validierung |
| `validation_exhausted` | Nacharbeit benötigt Entscheidung | Rework needs a decision | Validierung |
| `integration_queued` | Reintegrieren | Reintegrating | Validierung |
| `integration_retry` | Integration wird erneut versucht | Retrying integration | Validierung |
| `integration_checkout_blocked` | Merger wird fortgesetzt | Resuming Merger | Validierung |
| `integration_checkout_resume` | Git-Übernahme wird fortgesetzt | Resuming Git delivery | Validierung |
| `target_main_pending` | Factory-Integration läuft | Factory integration in progress | Validierung |
| `target_main_confirmed` | Warten auf Abnahme | Waiting for acceptance | Warten auf Abnahme |
| `waiting_acceptance` | Warten auf Abnahme | Waiting for acceptance | Warten auf Abnahme |
| `accepted` | Abgeschlossen | Completed | Nicht im Overview |
| `legacy_factory_confirmed` | Factory-Stand wird geprüft | Checking Factory state | Validierung |
| `merger_exhausted` | Merger benötigt Entscheidung | Merger needs a decision | Validierung |
| `recovery_queued` | Recovery eingereiht | Recovery queued | Orchestrator |
| `recovery_needs_reply` | Recovery: Antwort benötigt | Recovery: reply needed | Orchestrator |
| `state_unresolved` | Altabschluss prüfen | Check legacy completion | Orchestrator |
