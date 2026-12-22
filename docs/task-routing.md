# Prompt-Zuordnung und Sessionlimit

Implementierung: Server-Schema 25. Neue Prompt-Aufgaben (`SaveTask`) werden
automatisch geroutet; bestehende technische Tickets behalten ihren bisherigen
Scheduler-Ablauf.

## Bedienung

- Im Prompteditor schaltet **Ctrl-G** zwischen „Automatisch durch Orchestrator“
  und den Arbeitssessions des Projekts um.
- Eine ausgewählte Session ist fest gebunden. Belegte Sessions warten; fehlendes
  Abschlussarchiv, geändertes Profil oder eine geschlossene Session werden nicht
  durch eine neue Session umgangen.
- In der Projektliste öffnet **l** das Limit gleichzeitig arbeitender Sessions
  (1–16, Standard 1). Bereits akzeptierte Ausführungen werden durch eine Absenkung
  nicht unterbrochen; weitere Starts warten. Kurze schreibgeschützte
  Orchestrator-/Supervisor-Auswertungen zählen nicht als Arbeitssession.
- Die Diagnose kennzeichnet Modelläufe als `orchestrator` beziehungsweise
  `supervisor`. Routing-Begründungen stehen bei noch nicht zugeordneten Aufgaben.

## Ausführung

### Archivierung technischer Entscheidungssessions

Orchestrator- und Rückfragenauswertungen laufen ausschließlich im bestehenden
OpenCode-Dienst der Factory. Sie haben keinen Runner, Projekt-Arbeitsbereich,
Worktree, kopierten Projektstand oder MCP-Anschluss. Ihre technischen
OpenCode-Konfigurationsdaten liegen außerhalb der Projekt-Repositories.
`factory_list_runners` liefert die gespeicherte Runner-Präsenz und Fähigkeiten;
Datei-, Shell-, Git-, Delegations- und MCP-Tools sind ausgeschlossen.

Titelvergabe und optionale MCP-Zuordnung sind Metadatenarbeit und unabhängig
von Runner-Verfügbarkeit, Synchronisierung und Implementer-Kapazität. Ein
fehlgeschlagener Titellauf bleibt mit seinem Fehler im Verlauf sichtbar und
blockiert keine Umsetzung. MCP-Namen sind nur Zuordnungsdaten; der Orchestrator
verbindet oder benutzt diese MCPs nicht.

Memorizer- und Supervisor-Auswertungen verwenden ebenfalls kurze,
eigene OpenCode-Sessions. Nach bestätigter Ergebnisübernahme und vollständiger
Archivübertragung archiviert deren Runner diese Sessions auch in OpenCode.
Laufende Auswertungen und Sessions mit offenen Eingaben bleiben unverändert;
Arbeitssessions werden nicht automatisch archiviert. Verläufe werden nicht gelöscht.
Der Leerlauf-Nachlauf holt dies auch für ältere, bereits bestätigte Aufträge aus
dem Runner-Journal nach. Fehler werden mit begrenztem Retry-Abstand erneut versucht;
ein Neustart oder eine verlorene Bestätigung löst keine erneute Agentenausführung aus.

Die GUI bietet getrennte Projektseiten **Orchestrator**, **Supervisor** und
**Memorizer**, jeweils
mit **Offen** und **Archiv**. Die Sessionlisten und Instanzzähler sind nach Rolle
getrennt; Rückfragenauswertungen gehören zum Orchestrator, Wissensextraktion zum Memorizer.
Terminale Auswertungen erscheinen im Archiv, unabhängig davon, ob die native
OpenCode-Archivierung bereits erreichbar war. Auch fehlgeschlagene Auswertungen
bleiben dort lesbar; Suchfeld und Zähler gelten für den jeweiligen Tab.
Die Anzahl gleichzeitig arbeitender Sessions steht unter **Projekteinstellungen
→ Limits**. Unter **Projekteinstellungen → Supervisor** steht das Prüfintervall
in Minuten. Supervisor-Läufe sind auf der Supervisor-Seite sichtbar; Orchestrator
und Memorizer starten bei Bedarf und haben kein eigenes Prüfintervall.

Neue Intents starten in eigenen Arbeitssessions. Nur explizite Session-Folgeprompts
dürfen eine vorhandene Session fortsetzen. Die eigentliche Fortsetzung prüft
zusätzlich Besitzer, Epoche, Profil und Lifecycle-Sperren. Der Scheduler wählt
den Ausführungsrunner anhand der Projektvorgaben, Fähigkeiten und gespeicherten
Verfügbarkeit; die Orchestrator-Modellauswertung ist nicht an diesen Runner gebunden.

Auswertung und Aufgabenübergabe werden transaktional gespeichert. Ein Neustart
wiederholt keine bereits gespeicherte Entscheidung. Historische Runner-Auswertungen
werden beim nächsten Hintergrundlauf durch Factory-Auswertungen ersetzt; ihre
ursprünglichen Commands und Verläufe bleiben erhalten. Die konkrete Ausführung
bleibt am Ticket gespeichert, damit Folgeprompts in derselben Session nicht die
Ergebniszuordnung älterer Aufgaben überschreiben.

### Commit, Tag und Push

Explizit angeforderte Git-Schritte im Ziel-Checkout werden getrennt von der
Implementierung geplant. Bei „Implementiere X, dann commit, tag, push“ erhält die
Arbeitssession nur den Implementierungsauftrag. Der Runner übernimmt die Änderungen
mit dem bestehenden abgesicherten Verfahren und verwendet den tatsächlich dort
gelandeten Commit für Tag und Push. Ein reiner Git-Auftrag braucht keinen eigenen
Ausführungs-Worktree; `commit` übernimmt dann nur bereits gestagte Änderungen.

- Voraussetzung ist ein lokaler Projektordner auf dem Runner mit ausgechecktem
  Zielbranch. Fest ausgewählte Arbeitssessions umgehen das automatische Routing.
- Ohne Tag-Namen zählt der Runner standardmäßig Patch hoch. Minor und Major sind
  auf Anweisung möglich. Es zählen numerische Release-Tags in der Historie des
  Zielbranches; ohne einen solchen Tag beginnt die Reihe bei `v0.1.0`.
- Pushes brauchen einen eindeutigen Upstream oder einen ausdrücklich genannten,
  konfigurierten Remote. Branch und neuer Tag werden, falls beide anfallen,
  atomar gepusht. Keine Force-Pushes, Mirror-Pushes oder Tag-Überschreibungen.
- Scheitert die Übernahme, wird weder getaggt noch gepusht. Scheitert der Push
  später, bleiben lokale Commits und Tags erhalten. Nach einer Unterbrechung
  wird ein begonnener Git-Plan nicht automatisch wiederholt.
- Ob und welche Git-Aktionen ausgeführt wurden, steht im Auftragsergebnis.
  Runner ohne `target-git-v1` führen diese Pläne nicht aus.

## Abnahme und verbleibender Umfang

Dies ist die Aufgabenrouting-Komponente. Rueckfragenbeantwortung wurde mit Schema 26
ergaenzt (`question-orchestration.md`). Lokaler Anmeldeeinstieg und SSH-Sessions
sind in `project-readiness.md` und `ssh-sessions.md` dokumentiert.
Der Supervisor wird am Orchestrator automatisch eingerichtet, mit begrenztem
Budget und Vorrang fuer Aufgaben/Fragen. Erweiterte Kostenkontrolle,
vollstaendiger Remote-Login, erweiterte Wissensextraktion/Anhangarchivierung,
Hosting-Integration und Android/Push sind dadurch noch nicht abgeschlossen.
