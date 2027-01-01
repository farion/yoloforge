# Gemeinsamer Intent-Zustandsvertrag

Generiert aus `shared/intent-states.tsv`. Android und Desktop verwenden
dieselben Zustandskennungen, Bezeichnungen und Aktionsregeln.
Freitext ist kein Eingang dieses Vertrags.

**Implementierungsstatus:** Gemeinsamer Vertrag für Factory/API, Runner,
Desktop-GUI und Android, durch Vertrags- und Ablaufprüfungen abgesichert.
Schema 91 trennt Factory-Integration von lokalen Kopien und Runner-Abgleichen.
Schema 92 unterscheidet wartende, startende, laufende und wiederhergestellte Reviews.

Schema 135 trennt konkrete Fehler, automatische Wiederholung und erforderliche Nutzeraktivität;
Desktop und Android teilen die Statusnamen, Farben und sichtbaren Erklärungen.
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

Erforderliches koordiniertes Update: Factory/API (typed-intent-state-v7), Runner,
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

## Zustandsbaum und Anzeige

1. Orchestrator: Einreihung, Analyse und Zuteilung.
2. Implementer: Arbeitsbereich, Diskussion oder Umsetzung und Übergabe.
3. Validierung: Review, Merge mit main, einmalige Projektprüfung und ggf. Reparatur.
   Nacharbeit aus dem Review geht zurück zur Zuteilung. Eine Reparatur nach der
   Projektprüfung führt ohne zweiten Prüflauf zurück zur Integration.
4. Abnahme: Nach der Übernahme in main oder einem Review ohne Git-Änderung.
   Die Verteilung an Geräte ist kein weiterer Intent-Schritt.

Pill und Promptfuß beschreiben den Intent. Der Abschluss eines OpenCode-Turns
beendet nur dessen Aktivitätsanzeige. Die Erklärung unter der Pill konkretisiert
den aktuellen Schritt; sie bestimmt weder Spalte noch Farbe.

| Kennung | Lebenszyklus | Deutsch | English | Overview | Pill-Status | Gelb nach | Erklärung |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `backlog` | Backlog | Eingereiht | Queued | Orchestrator | technical | 15 min | Die Factory hat den Intent eingereiht. Als Nächstes wird der Auftrag zugeteilt. |
| `ready` | Ready | Bereit | Ready | Orchestrator | ready | — | Der Auftrag ist für die Zuteilung an einen Runner vorbereitet. |
| `in_progress` | InProgress | Implementieren | Implementing | Implementer | working | — | Der Implementer bearbeitet den Auftrag im Arbeitsbereich des Intents. |
| `review` | Review | Wartet auf Review | Waiting for review | Validierung | technical | 15 min | Der Intent wartet auf einen freien Reviewer. |
| `validating` | Validating | Review läuft | Review running | Validierung | working | — | Der Reviewer prüft das Ergebnis gegen den Auftrag. |
| `validation_queued` | Validating | Wartet auf Review | Waiting for review | Validierung | technical | 15 min | Der Intent wartet auf einen freien Reviewer. |
| `validation_starting` | Validating | Reviewer wird gestartet | Starting Reviewer | Validierung | working | — | Die Factory bereitet die Reviewer-Session vor und übermittelt den Prüfauftrag. |
| `validation_recovering` | Validating | Automatische Reparatur läuft | Automatic repair running | Validierung | working | — | Die Factory stellt die bestehende Ausführung automatisch wieder her. |
| `validation_needs_reply` | Validating | Antwort benötigt | Reply needed | Validierung | user | — | Der Agent wartet auf deine Antwort auf die offene Frage. |
| `validation_finalizing` | Validating | Review wird gespeichert | Saving review | Validierung | working | — | Die Review-Entscheidung wird gespeichert und verarbeitet. |
| `rework_queued` | ReworkQueued | Wartet auf Implementer | Waiting for Implementer | Orchestrator | technical | 15 min | Die Nacharbeit wartet auf einen freien Implementer und wird automatisch fortgesetzt. |
| `done` | Done | Abgeschlossen | Completed | Nicht im Overview | ready | — | Der Intent ist abgeschlossen. |
| `cancelled` | Cancelled | Abgebrochen | Cancelled | Nicht im Overview | inactive | — | Die Verarbeitung dieses Intents wurde abgebrochen. |
| `draft` | Backlog | Entwurf | Draft | Nicht im Overview | inactive | — | Der Intent ist gespeichert, aber noch nicht zur Verarbeitung eingereiht. |
| `dispatch_preparing` | Backlog | Orchestrator wird vorbereitet | Preparing Orchestrator | Orchestrator | working | — | Die Factory bereitet den Arbeitsbereich für die Analyse vor. |
| `dispatching` | Backlog | Analysiere Intent | Analyzing intent | Orchestrator | working | — | Der Orchestrator bestimmt die nächsten Schritte für diesen Intent. |
| `dispatch_waiting` | Backlog | Wartet auf Kapazität | Waiting for capacity | Orchestrator | technical | 15 min | Die verfügbaren Ausführungsplätze sind belegt. |
| `dispatch_retry` | Backlog | Wiederholung geplant | Retry scheduled | Orchestrator | technical | 5 min | Die Factory hat einen neuen Versuch für die Zuteilung des Auftrags eingeplant. |
| `dispatch_blocked` | Backlog | Interner Fehler | Internal error | Orchestrator | error | — | Die Factory konnte den Auftrag keinem Ausführungsplatz zuweisen. |
| `waiting_runner` | Backlog | Wartet auf Runner | Waiting for Runner | Orchestrator | technical | 1 min | Die Ausführung wartet auf die Verbindung mit dem zugeordneten Runner. |
| `waiting_source` | Backlog | Wartet auf Synchronisierung | Waiting for synchronization | Orchestrator | technical | 5 min | Der benötigte Projektstand wird mit dem Runner synchronisiert. |
| `waiting_session` | Backlog | Wartet auf Session | Waiting for session | Orchestrator | technical | 15 min | Die Session verarbeitet noch den vorherigen Auftrag. |
| `waiting_release` | Backlog | Wartet auf Release | Waiting for release | Orchestrator | technical | 15 min | Das laufende Release muss vor dem Start dieses Intents abgeschlossen sein. |
| `discussion_queued` | Backlog | Diskussion eingereiht | Discussion queued | Orchestrator | technical | 15 min | Die Diskussion ist eingereiht. Die Factory teilt ihr eine Session zu. |
| `discussion_preparing` | InProgress | Diskussion wird vorbereitet | Preparing discussion | Implementer | working | — | Der Runner bereitet den Arbeitsbereich und die Anhänge vor. |
| `discussion_running` | InProgress | Diskussion läuft | Discussion running | Implementer | working | — | Der Agent bearbeitet die Diskussion. |
| `discussion_needs_reply` | InProgress | Antwort benötigt | Reply needed | Implementer | user | — | Der Agent wartet auf deine Antwort auf die offene Frage. |
| `discussion_needs_decision` | InProgress | Entscheidung benötigt | Decision needed | Implementer | user | — | Die Diskussion ist abgeschlossen und benötigt deine Entscheidung über Umsetzung oder Abschluss. |
| `discussion_waiting_runner` | InProgress | Verbinde … | Connecting … | Implementer | technical | 1 min | Die Verbindung zur bestehenden Ausführung wird automatisch wiederhergestellt. |
| `discussion_closed` | Done | Diskussion abgeschlossen | Discussion closed | Nicht im Overview | ready | — | Die Diskussion wurde abgeschlossen. |
| `implementation_queued` | Backlog | Umsetzung eingereiht | Implementation queued | Orchestrator | technical | 15 min | Die Factory hat die Umsetzung eingereiht. Der Implementer hat den Auftrag noch nicht gestartet. |
| `implementation_preparing` | InProgress | Wird vorbereitet | Preparing | Implementer | working | — | Der Runner bereitet den Arbeitsbereich und die Anhänge vor. |
| `implementation_starting` | InProgress | Wird gestartet | Starting | Implementer | working | — | Die OpenCode-Session wird vorbereitet und der Auftrag zugestellt. |
| `implementation_needs_reply` | InProgress | Antwort benötigt | Reply needed | Implementer | user | — | Der Agent wartet auf deine Antwort auf die offene Frage. |
| `implementation_waiting_runner` | InProgress | Verbinde … | Connecting … | Implementer | technical | 1 min | Die Verbindung zur bestehenden Ausführung wird automatisch wiederhergestellt. |
| `execution_reconnecting` | InProgress | Verbinde … | Connecting … | Implementer | technical | 1 min | Die Verbindung zur bestehenden Ausführung wird automatisch wiederhergestellt. |
| `execution_restoring_session` | InProgress | Automatische Reparatur läuft | Automatic repair running | Implementer | working | — | Die Factory stellt die bestehende Ausführung automatisch wieder her. |
| `execution_delivering_prompt` | InProgress | Wird gestartet | Starting | Implementer | working | — | Die OpenCode-Session wird vorbereitet und der Auftrag zugestellt. |
| `execution_delivering_followup` | InProgress | Wird gestartet | Starting | Implementer | working | — | Die OpenCode-Session wird vorbereitet und der Auftrag zugestellt. |
| `execution_waiting_capacity` | InProgress | Wartet auf Kapazität | Waiting for capacity | Implementer | technical | 15 min | Die Nachricht ist gespeichert und wird automatisch in derselben Session zugestellt, sobald ein Ausführungsplatz frei wird. |
| `execution_model_missing` | InProgress | Modellproblem | Model problem | Implementer | error | — | Das für diesen Verarbeitungsschritt konfigurierte Modell fehlt oder kann nicht verwendet werden. |
| `execution_model_mismatch` | InProgress | Interner Fehler | Internal error | Implementer | error | — | Das gespeicherte Ausführungsmodell widerspricht dem unveränderlichen Auftrag. |
| `execution_waiting_session` | InProgress | Interner Fehler | Internal error | Implementer | error | — | Die zuvor verwaltete OpenCode-Session ist nicht mehr verfügbar. |
| `execution_waiting_prompt_receipt` | InProgress | Wartet auf OpenCode | Waiting for OpenCode | Implementer | technical | 1 min | OpenCode hat die übermittelte Nachricht noch nicht angenommen. |
| `execution_waiting_runtime` | InProgress | Wartet auf OpenCode | Waiting for OpenCode | Implementer | technical | 1 min | Die OpenCode-Laufzeitumgebung wird bereitgestellt. |
| `manual_held` | InProgress | Eingabe benötigt | Input needed | Implementer | user | — | Die manuell übernommene Session wartet auf deinen nächsten Prompt oder die Übergabe an die Factory. |
| `implementation_saving` | InProgress | Snapshot und Verlauf werden gesichert | Saving snapshot and history | Implementer | working | — | Der Runner sichert den Review-Snapshot und den Sessionverlauf lokal. |
| `handoff_pending` | InProgress | Wartet auf Runner-Bestätigung | Waiting for Runner confirmation | Implementer | technical | 1 min | Der Runner gleicht die gespeicherte Freigabe mit OpenCode ab. |
| `handoff_blocked` | RecoveryQueued | Interner Fehler | Internal error | Orchestrator | error | — | Die Factory konnte den Arbeitsstand des Implementers nicht an den Reviewer übergeben. |
| `snapshot_retry` | InProgress | Ergebnis wird gespeichert | Saving result | Validierung | working | — | Verlauf und Arbeitsstand werden für die weitere Verarbeitung gespeichert. |
| `validation_manual_queued` | Validating | Wartet auf Review | Waiting for review | Validierung | technical | 15 min | Der Intent wartet auf einen freien Reviewer. |
| `validation_blocked` | RecoveryQueued | Interner Fehler | Internal error | Validierung | error | — | Die Factory konnte den Review des gespeicherten Arbeitsstands nicht abschließen. |
| `validation_exhausted` | RecoveryQueued | Review wird fortgesetzt | Resuming review | Validierung | working | — | Die Factory startet den Review des gespeicherten Arbeitsstands mit den aktuellen Nutzervorgaben erneut. |
| `integration_queued` | InProgress | Wartet auf Integration | Waiting for integration | Validierung | technical | 5 min | Das geprüfte Ergebnis wartet auf seine Übernahme in den Factory-Stand. |
| `integration_retry` | InProgress | Git Merge | Git Merge | Validierung | working | — | Das geprüfte Ergebnis wird in den Factory-Stand integriert. |
| `integration_agent_merge` | InProgress | Agent Merge | Agent Merge | Validierung | working | — | Der Agent löst Merge-Konflikte für die Integration in den Factory-Stand. |
| `integration_checkout_blocked` | InProgress | Automatische Reparatur läuft | Automatic repair running | Validierung | working | — | Die Factory stellt die bestehende Ausführung automatisch wieder her. |
| `integration_checkout_resume` | InProgress | Git Merge | Git Merge | Validierung | working | — | Das geprüfte Ergebnis wird in den Factory-Stand integriert. |
| `target_main_pending` | InProgress | Git Merge | Git Merge | Validierung | working | — | Das geprüfte Ergebnis wird in den Factory-Stand integriert. |
| `target_main_confirmed` | Done | Wartet auf Abnahme | Waiting for acceptance | Warten auf Abnahme | user | — | Das Ergebnis ist in main übernommen. Prüfe das Ergebnis und nimm den Intent ab oder fordere Nacharbeit an. |
| `waiting_acceptance` | Done | Wartet auf Abnahme | Waiting for acceptance | Warten auf Abnahme | user | — | Der Review ist abgeschlossen. Du kannst den Intent abnehmen oder Nacharbeit anfordern. |
| `accepted` | Done | Abgeschlossen | Completed | Nicht im Overview | ready | — | Der Intent ist abgeschlossen. |
| `legacy_factory_confirmed` | InProgress | Interner Fehler | Internal error | Validierung | error | — | Der frühere Abschluss enthält keinen zugehörigen Integrationsstand in main. |
| `merger_exhausted` | RecoveryQueued | Entscheidung benötigt | Decision needed | Validierung | user | — | Die Integration ist wiederholt fehlgeschlagen und benötigt deine Entscheidung zum weiteren Vorgehen. |
| `recovery_queued` | RecoveryQueued | Wiederholung geplant | Retry scheduled | Orchestrator | technical | 5 min | Die Factory hat die Wiederaufnahme des unterbrochenen Auftrags eingereiht. |
| `recovery_needs_reply` | RecoveryQueued | Antwort benötigt | Reply needed | Orchestrator | user | — | Der Agent wartet auf deine Antwort auf die offene Frage. |
| `state_unresolved` | RecoveryQueued | Interner Fehler | Internal error | Orchestrator | error | — | Die Factory konnte den gespeicherten Auftrag seiner Ausführung nicht zuordnen. |
| `token_limit` | Backlog | Tokenlimit | Token limit | Orchestrator | error | — | Das konfigurierte Tokenlimit verhindert den Start dieses Verarbeitungsschritts. |
| `mcp_problem` | Backlog | MCP Problem | MCP problem | Orchestrator | error | — | Ein optionales MCP ist nicht verfügbar. Die Factory lässt es bei der Ausführung aus. |
| `model_problem` | Backlog | Modellproblem | Model problem | Orchestrator | error | — | Das für diesen Verarbeitungsschritt konfigurierte Modell fehlt oder kann nicht verwendet werden. |
| `runner_unavailable` | Backlog | Runner nicht verfügbar | Runner unavailable | Orchestrator | error | — | Der fest zugeordnete Runner kann nicht mehr verwendet werden. |
| `runner_incompatible` | Backlog | Inkompatibler Runner | Incompatible Runner | Orchestrator | error | — | Der zugeordnete Runner unterstützt eine benötigte Ausführungsfunktion nicht. |
| `source_unavailable` | Backlog | Projektquelle nicht erreichbar | Project source unavailable | Orchestrator | error | — | Die externe Projektquelle kann nicht geladen werden. |
| `execution_mcp_problem` | InProgress | MCP Problem | MCP problem | Implementer | error | — | Ein optionales MCP ist nicht verfügbar. Die Factory lässt es bei der Ausführung aus. |
| `storage_full` | InProgress | Speicher voll | Storage full | Implementer | error | — | Der Speicher reicht für den nächsten Verarbeitungsschritt nicht aus. |
| `permission_denied` | InProgress | Keine Rechte | Permission denied | Implementer | error | — | Fehlende Zugriffsrechte verhindern den nächsten Verarbeitungsschritt. |
| `file_missing` | InProgress | Externe Datei fehlt | External file missing | Implementer | error | — | Eine ausdrücklich angegebene externe Datei ist nicht mehr verfügbar. |
| `git_failure` | InProgress | Gitfehler | Git error | Implementer | error | — | Eine Git-Operation verhindert die weitere Verarbeitung. |
| `service_unavailable` | InProgress | Dienst nicht verfügbar | Service unavailable | Implementer | error | — | Ein erforderlicher Dienst kann nicht automatisch wieder bereitgestellt werden. |
| `internal_failure` | InProgress | Interner Fehler | Internal error | Implementer | error | — | Bei der Verarbeitung des Implementer-Auftrags ist ein interner Fehler aufgetreten. |
| `validation_model_problem` | Validating | Modellproblem | Model problem | Validierung | error | — | Das für diesen Verarbeitungsschritt konfigurierte Modell fehlt oder kann nicht verwendet werden. |
| `validation_storage_full` | Validating | Speicher voll | Storage full | Validierung | error | — | Der Speicher reicht für den nächsten Verarbeitungsschritt nicht aus. |
| `validation_permission_denied` | Validating | Keine Rechte | Permission denied | Validierung | error | — | Fehlende Zugriffsrechte verhindern den nächsten Verarbeitungsschritt. |
| `validation_git_failure` | InProgress | Gitfehler | Git error | Validierung | error | — | Eine Git-Operation verhindert die weitere Verarbeitung. |
| `validation_service_unavailable` | Validating | Dienst nicht verfügbar | Service unavailable | Validierung | error | — | Ein erforderlicher Dienst kann nicht automatisch wieder bereitgestellt werden. |
| `waiting_capacity` | Backlog | Wartet auf Implementer | Waiting for Implementer | Orchestrator | technical | 15 min | Alle Implementer-Plätze sind belegt. Der Intent startet automatisch, sobald ein Platz frei wird. |
| `waiting_worktree` | InProgress | Wartet auf Worktree | Waiting for worktree | Implementer | technical | 15 min | Ein anderer laufender Vorgang verwendet denselben Arbeitsbereich. |
| `waiting_synchronization` | Backlog | Wartet auf Synchronisierung | Waiting for synchronization | Orchestrator | technical | 5 min | Der benötigte Projektstand wird mit dem Runner synchronisiert. |
| `integration_model_problem` | InProgress | Modellproblem | Model problem | Validierung | error | — | Das für diesen Verarbeitungsschritt konfigurierte Modell fehlt oder kann nicht verwendet werden. |
| `integration_failure` | InProgress | Interner Fehler | Internal error | Validierung | error | — | Die Factory konnte die Übernahme des freigegebenen Ergebnisses in main nicht abschließen. |
| `integration_reconnecting` | InProgress | Verbinde … | Connecting … | Validierung | technical | 1 min | Die Verbindung zur bestehenden Ausführung wird automatisch wiederhergestellt. |
| `validation_token_limit` | Validating | Tokenlimit | Token limit | Validierung | error | — | Das konfigurierte Tokenlimit verhindert den Start dieses Verarbeitungsschritts. |
| `implementation_needs_approval` | InProgress | Freigabe benötigt | Approval needed | Implementer | user | — | Ein Tool benötigt deine Freigabe für die angeforderte Aktion. |
| `discussion_needs_approval` | InProgress | Freigabe benötigt | Approval needed | Implementer | user | — | Ein Tool benötigt deine Freigabe für die angeforderte Aktion. |
| `validation_needs_approval` | Validating | Freigabe benötigt | Approval needed | Validierung | user | — | Ein Tool benötigt deine Freigabe für die angeforderte Aktion. |
| `validation_mcp_problem` | Validating | MCP Problem | MCP problem | Validierung | error | — | Ein optionales MCP ist nicht verfügbar. Die Factory lässt es bei der Ausführung aus. |
| `validation_waiting_worktree` | Validating | Wartet auf Worktree | Waiting for worktree | Validierung | technical | 15 min | Ein anderer laufender Vorgang verwendet denselben Arbeitsbereich. |
| `execution_waiting_turn` | InProgress | Wartet auf Session | Waiting for session | Implementer | technical | 15 min | Der vorherige Auftrag in derselben Session läuft noch und die Factory setzt diesen Auftrag anschließend automatisch fort. |
| `validation_waiting_turn` | Validating | Wartet auf Session | Waiting for session | Validierung | technical | 15 min | Der vorherige Auftrag in derselben Session läuft noch und die Factory setzt diesen Auftrag anschließend automatisch fort. |
| `source_git_conflict` | Backlog | Gitkonflikt | Git conflict | Orchestrator | error | — | Ein Gitkonflikt in der Projektsynchronisierung verhindert einen gemeinsamen Ausgangsstand für neue Aufträge. |
| `execution_compaction_queued` | InProgress | Wartet auf Compaction | Waiting for compaction | Implementer | technical | 5 min | Der Runner wartet auf einen geeigneten Zeitpunkt für die angeforderte Compaction derselben Session. |
| `execution_compacting` | InProgress | Context wird komprimiert | Compacting context | Implementer | working | — | OpenCode komprimiert den Context der bestehenden Session und der Runner liest anschließend den nächsten Ausführungszustand. |
| `execution_compaction_reconciling` | InProgress | Compaction wird abgeglichen | Reconciling compaction | Implementer | technical | dauerhaft blau | Der Runner liest den Zustand der bereits angeforderten Compaction erneut ohne die Anforderung nochmals zu senden. |
| `validation_compaction_queued` | Validating | Wartet auf Compaction | Waiting for compaction | Validierung | technical | 5 min | Der Runner wartet auf einen geeigneten Zeitpunkt für die angeforderte Compaction derselben Session. |
| `validation_compacting` | Validating | Context wird komprimiert | Compacting context | Validierung | working | — | OpenCode komprimiert den Context der bestehenden Session und der Runner liest anschließend den nächsten Ausführungszustand. |
| `validation_compaction_reconciling` | Validating | Compaction wird abgeglichen | Reconciling compaction | Validierung | technical | dauerhaft blau | Der Runner liest den Zustand der bereits angeforderten Compaction erneut ohne die Anforderung nochmals zu senden. |
| `execution_pausing` | InProgress | Pausieren | Pausing | Implementer | working | — | Der Runner verarbeitet den angeforderten Session-Stopp und liest den aktuellen Zustand erneut. |
| `execution_paused` | InProgress | Wartet auf Fortsetzung | Waiting for resumption | Implementer | technical | 1 min | Die Factory hebt die bisherige manuelle Pause automatisch auf; der Runner setzt dieselbe Session fort. |
| `execution_resuming` | InProgress | Fortsetzen | Resuming | Implementer | working | — | Der Runner hebt die Pause derselben Session automatisch auf und setzt die Verarbeitung fort. |
| `validation_pausing` | Validating | Pausieren | Pausing | Validierung | working | — | Der Runner verarbeitet den angeforderten Session-Stopp und liest den aktuellen Zustand erneut. |
| `validation_paused` | Validating | Wartet auf Fortsetzung | Waiting for resumption | Validierung | technical | 1 min | Die Factory hebt die bisherige manuelle Pause automatisch auf; der Runner setzt dieselbe Session fort. |
| `validation_resuming` | Validating | Fortsetzen | Resuming | Validierung | working | — | Der Runner hebt die Pause derselben Session automatisch auf und setzt die Verarbeitung fort. |
| `execution_control_failure` | InProgress | Session-Steuerungsfehler | Session control error | Implementer | error | — | Der angeforderte Steuerungsschritt ist fehlgeschlagen und der Runner versucht denselben Schritt für dieselbe Session erneut. |
| `validation_control_failure` | Validating | Session-Steuerungsfehler | Session control error | Validierung | error | — | Der angeforderte Steuerungsschritt ist fehlgeschlagen und der Runner versucht denselben Schritt für dieselbe Session erneut. |
| `validation_file_missing` | Validating | Externe Datei fehlt | External file missing | Validierung | error | — | Eine ausdrücklich angegebene externe Datei ist nicht mehr verfügbar. |
| `validation_review_failed` | Validating | Review fehlgeschlagen | Review failed | Validierung | error | — | Der letzte Review ist fehlgeschlagen. Die Factory versucht es automatisch erneut. |
| `integration_check_queued` | InProgress | Wartet auf Validierung | Waiting for validation | Validierung | technical | 5 min | Der Merge mit main ist vorbereitet. Die Factory wartet auf einen verfügbaren Validierungs-Runner. |
| `integration_check_preparing` | InProgress | Validierung wird vorbereitet | Preparing validation | Validierung | working | — | Der Runner stellt den zusammengeführten Projektstand für die einmalige Validierung bereit. |
| `integration_check_running` | InProgress | Validierung läuft | Validation running | Validierung | working | — | Der Runner prüft den zusammengeführten Stand vor der Übernahme in main. |
| `integration_repair_queued` | InProgress | Wartet auf Reparatur | Waiting for repair | Validierung | technical | 5 min | Die Validierung war nicht erfolgreich. Die Factory plant die automatische Reparatur ohne zweiten Prüflauf. |
| `integration_repair_running` | InProgress | Reparatur läuft | Repair running | Validierung | working | — | Der Integrator bearbeitet den Fehler aus der Validierung. Die Factory übernimmt die Reparatur ohne zweiten Prüflauf. |
| `integration_bug` | InProgress | Bug erkannt | Bug detected | Validierung | error | — | Ein interner Softwarefehler verhindert die Integrationsprüfung. Der konkrete Fehler steht im Statusdetail. Nach der Behebung läuft der Auftrag automatisch weiter. |
