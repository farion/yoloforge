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
Es werden ausschließlich die unten aufgeführten Statuskennungen akzeptiert.
Lokale Änderungen werden ausschließlich
nach ausdrücklichem Einreichen zur Factory übertragen.

Erforderliches koordiniertes Update: Factory/API (Schema 97),
Desktop-GUI und Android. Alte Zustandsverträge werden ausdrücklich
abgewiesen; kein Freitext- oder Vollsnapshot-Fallback.

Pill-Status (einschließlich Rahmen und Statusicons): ready = grün, working = blau,
technical = lila, user = gelb, error = rot, inactive = grau.
UI-Akzente, Log-Level und native OpenCode-Inhalte sind davon unabhängig.

Die Intent-Kachel zeigt fünf Meilensteine: Eingereiht, Implementiert, Gereviewed,
Integriert und Abgenommen. Ist nach dem Review keine Git-Übernahme nötig, gilt
die Integrationsstufe als erledigt. Wartet ein Meilenstein auf eine Nutzeraktion,
ist sein Icon gelb und animiert nicht.

| Kennung | Deutsch | English | Overview | Pill-Status |
| --- | --- | --- | --- | --- |
| `backlog` | Eingereiht | Queued | Orchestrator | technical |
| `ready` | Bereit | Ready | Orchestrator | ready |
| `in_progress` | Implementieren | Implementing | Implementer | working |
| `review` | Wartet auf Review | Waiting for review | Validierung | technical |
| `validating` | In Validierung | In validation | Validierung | working |
| `validation_queued` | Wartet auf Reviewer | Waiting for Reviewer | Validierung | technical |
| `validation_starting` | Reviewer wird gestartet | Starting Reviewer | Validierung | working |
| `validation_recovering` | Reviewer wird wiederhergestellt | Recovering Reviewer | Validierung | working |
| `validation_needs_reply` | Reviewer benötigt Antwort | Reviewer needs a reply | Validierung | user |
| `validation_finalizing` | Review wird gespeichert | Saving review | Validierung | working |
| `rework_queued` | Nacharbeit eingereiht | Rework queued | Orchestrator | technical |
| `done` | Abgeschlossen | Completed | Nicht im Overview | ready |
| `cancelled` | Abgebrochen | Cancelled | Nicht im Overview | inactive |
| `draft` | Entwurf | Draft | Nicht im Overview | inactive |
| `dispatch_preparing` | Orchestrator wird vorbereitet | Preparing Orchestrator | Orchestrator | working |
| `dispatching` | Dispatching | Dispatching | Orchestrator | working |
| `dispatch_waiting` | Orchestrator wartet | Orchestrator waiting | Orchestrator | technical |
| `dispatch_retry` | Wartet auf Wiederholung | Waiting to retry | Orchestrator | technical |
| `dispatch_blocked` | Dispatching blockiert | Dispatching blocked | Orchestrator | error |
| `waiting_runner` | Wartet auf Runner | Waiting for Runner | Orchestrator | technical |
| `waiting_source` | Warte auf freien Runner | Waiting for an available Runner | Orchestrator | technical |
| `waiting_session` | Wartet auf Session | Waiting for session | Orchestrator | technical |
| `waiting_release` | Wartet auf Release | Waiting for release | Orchestrator | technical |
| `discussion_queued` | Diskussion eingereiht | Discussion queued | Orchestrator | technical |
| `discussion_preparing` | Diskussion wird vorbereitet | Preparing discussion | Implementer | working |
| `discussion_running` | Diskussion läuft | Discussion running | Implementer | working |
| `discussion_needs_reply` | Diskussion: Antwort benötigt | Discussion: reply needed | Implementer | user |
| `discussion_needs_decision` | Diskussion: Entscheidung benötigt | Discussion: decision needed | Implementer | user |
| `discussion_waiting_runner` | Wartet auf Runner-Rückmeldung | Waiting for Runner update | Implementer | technical |
| `discussion_closed` | Diskussion abgeschlossen | Discussion closed | Nicht im Overview | ready |
| `implementation_queued` | Umsetzung eingereiht | Implementation queued | Orchestrator | technical |
| `implementation_preparing` | Wird vorbereitet | Preparing | Implementer | working |
| `implementation_starting` | Wird gestartet | Starting | Implementer | working |
| `implementation_needs_reply` | Antwort benötigt | Reply needed | Implementer | user |
| `implementation_waiting_runner` | Wartet auf Runner-Rückmeldung | Waiting for Runner update | Implementer | technical |
| `execution_reconnecting` | Runner verbindet sich mit OpenCode | Runner reconnecting to OpenCode | Implementer | technical |
| `execution_restoring_session` | OpenCode-Session wird neu angelegt | Recreating OpenCode session | Implementer | working |
| `execution_delivering_prompt` | Runner übermittelt Prompt an OpenCode | Runner delivering prompt to OpenCode | Implementer | working |
| `execution_delivering_followup` | Runner übermittelt Zwischenprompt | Runner delivering follow-up | Implementer | working |
| `execution_model_missing` | Modellzugang ist nicht vollständig konfiguriert | Model access configuration is incomplete | Implementer | error |
| `execution_model_mismatch` | Gespeicherte Modellzuordnung weicht vom Auftrag ab | Saved model assignment differs from command | Implementer | error |
| `execution_waiting_session` | OpenCode-Session fehlt | OpenCode session missing | Implementer | error |
| `execution_waiting_prompt_receipt` | Wartet auf Prompt-Annahme durch OpenCode | Waiting for OpenCode prompt admission | Implementer | technical |
| `execution_waiting_runtime` | Wartet auf OpenCode-Laufzeitumgebung | Waiting for OpenCode runtime | Implementer | technical |
| `manual_held` | Wartet auf Prompt oder Übergabe | Waiting for prompt or handoff | Implementer | user |
| `handoff_pending` | Übergabe an Factory läuft | Handing over to Factory | Implementer | working |
| `handoff_blocked` | Fehler bei der Übergabe | Handoff error | Orchestrator | error |
| `snapshot_retry` | Review-Snapshot wird erneut gesichert | Retrying review snapshot | Validierung | working |
| `validation_manual_queued` | Wartet auf Reviewer | Waiting for Reviewer | Validierung | technical |
| `validation_blocked` | Validierung blockiert | Validation blocked | Validierung | error |
| `validation_exhausted` | Nacharbeit benötigt Entscheidung | Rework needs a decision | Validierung | user |
| `integration_queued` | Wartet auf Integration | Waiting for integration | Validierung | technical |
| `integration_retry` | Integration wird erneut versucht | Retrying integration | Validierung | working |
| `integration_checkout_blocked` | Integrator wird fortgesetzt | Resuming Integrator | Validierung | working |
| `integration_checkout_resume` | Git-Übernahme wird fortgesetzt | Resuming Git delivery | Validierung | working |
| `target_main_pending` | Factory-Integration läuft | Factory integration in progress | Validierung | working |
| `target_main_confirmed` | Warten auf Abnahme | Waiting for acceptance | Warten auf Abnahme | user |
| `waiting_acceptance` | Warten auf Abnahme | Waiting for acceptance | Warten auf Abnahme | user |
| `accepted` | Abgeschlossen | Completed | Nicht im Overview | ready |
| `legacy_factory_confirmed` | Factory-Stand wird geprüft | Checking Factory state | Validierung | user |
| `merger_exhausted` | Integrator benötigt Entscheidung | Integrator needs a decision | Validierung | user |
| `recovery_queued` | Recovery eingereiht | Recovery queued | Orchestrator | technical |
| `recovery_needs_reply` | Recovery: Antwort benötigt | Recovery: reply needed | Orchestrator | user |
| `state_unresolved` | Altabschluss prüfen | Check legacy completion | Orchestrator | user |
