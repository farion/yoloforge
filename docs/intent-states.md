# Gemeinsamer Intent-Zustandsvertrag

Generiert aus `shared/intent-states.tsv`. Android und Desktop verwenden
dieselben Zustandskennungen, Bezeichnungen und Aktionsregeln.
Freitext ist kein Eingang dieses Vertrags.

**Implementierungsstatus:** Gemeinsamer Vertrag für Factory/API, Runner,
Desktop-GUI und Android, durch Vertrags- und Ablaufprüfungen abgesichert.
Er wird mit dem koordinierten Update auf Schema 86 aktiviert.

`Erledigt` zeigt bestätigte Abschlüsse für höchstens 120.000 ms ab
`state_changed_unix_ms` (bei zukünftiger Serverzeit ab erster Beobachtung).
Titel- und Erläuterungsänderungen verlängern die Anzeige nicht.
Danach bleiben diese Intents im Archiv, nicht im Overview.
Ohne gültigen Zustandszeitpunkt wird keine neue Erledigt-Anzeige erfunden.
`draft` und `cancelled` werden nie im Overview angezeigt.

`done` bezeichnet einen belegten Abschluss ohne Git-Übernahme;
`target_main_confirmed` verlangt die passende Ziel-main-Quittung.
Eine gespeicherte Factory-Integration allein genügt nicht.

Erforderliches koordiniertes Update: Factory/API (Schema 86), Runner,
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
| `rework_queued` | Nacharbeit hat Vorrang | Rework takes priority | Implementer |
| `done` | Abgeschlossen | Completed | Erledigt (2 Minuten) |
| `cancelled` | Abgebrochen | Cancelled | Nicht im Overview |
| `draft` | Entwurf | Draft | Nicht im Overview |
| `dispatch_preparing` | Orchestrator wird vorbereitet | Preparing Orchestrator | Orchestrator |
| `dispatching` | Dispatching | Dispatching | Orchestrator |
| `dispatch_waiting` | Orchestrator wartet | Orchestrator waiting | Orchestrator |
| `dispatch_retry` | Wartet auf Wiederholung | Waiting to retry | Orchestrator |
| `dispatch_blocked` | Dispatching blockiert | Dispatching blocked | Orchestrator |
| `waiting_runner` | Wartet auf Runner | Waiting for Runner | Orchestrator |
| `waiting_source` | Wartet auf Projektquelle | Waiting for project source | Orchestrator |
| `waiting_session` | Wartet auf Session | Waiting for session | Orchestrator |
| `discussion_queued` | Diskussion eingereiht | Discussion queued | Orchestrator |
| `discussion_preparing` | Diskussion wird vorbereitet | Preparing discussion | Implementer |
| `discussion_running` | Diskussion läuft | Discussion running | Implementer |
| `discussion_needs_reply` | Diskussion: Antwort benötigt | Discussion: reply needed | Implementer |
| `discussion_needs_decision` | Diskussion: Entscheidung benötigt | Discussion: decision needed | Implementer |
| `discussion_uncertain` | Diskussion: Ausführungsnachweis fehlt | Discussion: execution proof missing | Implementer |
| `discussion_closed` | Diskussion abgeschlossen | Discussion closed | Erledigt (2 Minuten) |
| `implementation_queued` | Umsetzung eingereiht | Implementation queued | Orchestrator |
| `implementation_preparing` | Wird vorbereitet | Preparing | Implementer |
| `implementation_starting` | Wird gestartet | Starting | Implementer |
| `implementation_needs_reply` | Antwort benötigt | Reply needed | Implementer |
| `implementation_uncertain` | Ausführungsnachweis fehlt | Execution proof missing | Implementer |
| `manual_held` | Session wird manuell geführt | Session under manual control | Implementer |
| `handoff_pending` | Übergabe an Factory läuft | Handing over to Factory | Implementer |
| `handoff_blocked` | Übergabe blockiert | Handoff blocked | Implementer |
| `snapshot_retry` | Review-Snapshot wird erneut gesichert | Retrying review snapshot | Validierung |
| `validation_manual_queued` | Validierung eingereiht | Validation queued | Validierung |
| `validation_blocked` | Validierung blockiert | Validation blocked | Validierung |
| `validation_exhausted` | Nacharbeit benötigt Entscheidung | Rework needs a decision | Validierung |
| `integration_queued` | Reintegrieren | Reintegrating | Validierung |
| `integration_retry` | Integration wird erneut versucht | Retrying integration | Validierung |
| `integration_checkout_blocked` | Merge blockiert: lokale Änderungen | Merge blocked: local changes | Validierung |
| `integration_checkout_resume` | Git-Übernahme wird fortgesetzt | Resuming Git delivery | Validierung |
| `target_main_pending` | Zielbranch wird abgeglichen | Reconciling target branch | Validierung |
| `target_main_blocked` | Ziel-main-Übernahme blockiert | Target-main delivery blocked | Validierung |
| `target_main_confirmed` | Abgeschlossen | Completed | Erledigt (2 Minuten) |
| `legacy_factory_confirmed` | Ziel-main wird nachgeprüft | Rechecking target main | Validierung |
| `merger_exhausted` | Merger benötigt Entscheidung | Merger needs a decision | Validierung |
| `recovery_queued` | Recovery eingereiht | Recovery queued | Orchestrator |
| `recovery_needs_reply` | Recovery: Antwort benötigt | Recovery: reply needed | Orchestrator |
| `state_unresolved` | Altabschluss prüfen | Check legacy completion | Orchestrator |
