# Abhängigkeitengesteuerte Ticketplanung

Projekte sind standardmäßig aktiv. Intents lassen sich in der Desktop-Oberfläche erstellen und freigeben.
Neue Projekte erlauben standardmäßig zwei gleichzeitige Arbeitssessions.
Bereits gespeicherte Projektlimits bleiben unverändert.
Ein kompatibler Runner richtet die Standardplanung ein;
ohne explizite Provider-/Modell-ID wird kein Agent gestartet. Neue Prompts
aktivieren auch eine zuvor konfigurierte Legacy-Planung.
Ein freigegebener Intent weckt den Scheduler direkt nach dem Speichern.
Entwürfe starten keine Planung. Der periodische Lauf bleibt für spätere
Wiederholungen und Zustandswechsel erhalten.
Factory kann für neue Intents auf einen passenden Online-Runner wechseln.
Eine projektweite Runner-Zuordnung gibt es nicht. Für lokale Projektpfade braucht der Runner
eine Projektbindung oder muss auf demselben Rechner laufen. Bestehende Sessions
und ausdrücklich an einem Intent gewählte Runner werden nicht verschoben.
Ein Projekt kann pausiert oder fortgesetzt werden.
Die Pause verhindert neue Starts einschließlich noch nicht angenommener Aufträge;
bereits angenommene Arbeit läuft weiter. Neue Prompts werden währenddessen gespeichert.

Die folgenden API/CLI-Steuerungen bleiben für bestehende Tickets verfügbar.
Tickets in `backlog` oder `ready`, deren Abhängigkeiten ausdrücklich `done` sind,
werden berücksichtigt. `cancelled`
erfüllt keine Abhängigkeit. Abhängigkeiten müssen im selben Projekt liegen;
Zyklen und nachträgliche Änderungen bereits zugeordneter Tickets werden abgewiesen.

```sh
yoloforge ticket dependencies TICKET --expected-revision REV \
  --depends-on PREREQUISITE
yoloforge scheduler PROJECT
yoloforge scheduler-set PROJECT --expected-revision 0 --enabled \
  --runner RUNNER_A --runner RUNNER_B --max-parallel 2
```

Zum Deaktivieren dieselbe Konfiguration mit aktueller Revision und ohne
`--enabled` senden. Bereits eingereihte Aufträge werden dadurch nicht abgebrochen.
`--request-id` ermöglicht unverändertes Replay.

## Projektweite Reihenfolge und direkte Beziehungen

Desktop und Android zeigen in der Overview die gespeicherte Reihenfolge wartender
Orchestrator-Intents. Desktop unterstützt Drag & Drop mit Einfügemarkierung,
Alt+Pfeil hoch/runter und das Kontextmenü. Auf Touch wählt langes Drücken eine
Kachel aus; die gemeinsamen Compose-Aktionen verschieben sie nach oben oder unten.
Laufende Kacheln behalten ihre Position und können nicht umsortiert werden.

`POST /v1/projects/{id}/intent-order` erwartet `request_id`,
`expected_revision` (Revision der Scheduler-Policy), `intent` und `before`.
`before: null` hängt den Intent an die wartende Reihe an. Eine veraltete Revision
oder inzwischen gestartete Endpunkte weisen die Mutation zurück. Wiederholungen
derselben Anfrage verwenden den bestehenden Receipt-Mechanismus.
Die relationale Reihenfolge bleibt über Neustarts und Clientwechsel erhalten;
Scheduler und Umsortierung sperren dieselbe Policy. Voraussetzungen werden
weiterhin vor jeder Zulassung geprüft, unabhängig von der Position.

Hover, Fokus oder Touch-Auswahl zeigen ausschließlich direkte Voraussetzungen
(cyan, gestrichelt, Pfeil zur Auswahl) und direkte abhängige Intents
(sandfarben, durchgezogen, Pfeil von der Auswahl). Statusfarben bleiben erhalten.
Hinweise nennen außerhalb des sichtbaren Bereichs liegende Endpunkte mit Titel;
die Auswahl löst weder Navigation noch automatisches Scrollen aus.

Der Scheduler priorisiert dringende Tickets und verteilt sie auf die konfigurierten
Runner mit den wenigsten aktiven Streams. Eine Zuweisung legt atomar einen
Stream und Worktree-Auftrag an und setzt das Ticket auf
`in_progress`. Der gespeicherte Tickettext wird nach erfolgreicher Vorbereitung
genau einmal als Agentenauftrag eingereiht. Serverneustarts und konkurrierende
Ticks erzeugen keine zweite Zuweisung oder einen zweiten Start.

Das Parallelitätslimit zählt auch manuelle Streams mit offenen Tickets und
laufende Aufträge. Bei Prompt-Aufgaben gibt ein finales Ergebnis den Planungsplatz
frei, ohne manuelles Abschließen. Laufende Rückfragen belegen ihn weiterhin.
Das gilt auch für alte automatisch eingeplante Tickets; manuelles Done ist zum
Freigeben des Planungsplatzes nicht erforderlich.
Agentenerfolg ist weiterhin kein Nachweis einer beendeten Runtime. Bei lokalen
Projektordnern uebernimmt der Runner erfolgreiche Ergebnisse automatisch, sofern
der Zielstand unveraendert und sauber ist (`result-publication.md`).
Offline-Runner behalten ihre persistente Queue; es gibt keine automatische
Umverteilung oder Wiederholung fehlgeschlagener Ausführungen. Der Scheduler
provisioniert keine Container und beantwortet keine Rückfragen. Dafür gelten
weiterhin die vorhandenen Runner-Voraussetzungen beziehungsweise offene Pakete.

Lokal geprüft: Abhängigkeitszyklen, Priorisierung, Verteilung, Parallelitätslimit,
konkurrierende Datenbankverbindungen und Neustart zwischen Vorbereitung
und Agentenstart (`cargo test -p factoryd --test scheduler --locked`).
