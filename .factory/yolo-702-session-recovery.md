# YOLO-702: Session-Wiederaufnahme und Teststart

## Beobachtung aus den verfügbaren Runner-Diagnosen

Der Windows-Runner meldete sich online mit OpenCode 2.4.1.
Für Command `a5889998-4f60-4f76-a739-3c15b409bf6b` wiederholten sich
im abgerufenen Zeitbereich `1797976299429` bis `1797976612807`:

1. `OpenCode-Session fehlt; erneutes Senden eines Worker-Prompts ist gesperrt`
2. `deferred; journal retained, retry follows: Archive session missing`

Die Ursache der dauerhaften Blockade liegt in der Zustandsverarbeitung:
`agent::advance` behandelte den bestätigten Verlust eines bereits versuchten
Worker-Prompts als allgemeinen Fehler; `agent::step` wandelte diesen in
`Unknown` um. Der Ausführungspfad versuchte anschließend erneut, die
nicht mehr vorhandene native Session zu archivieren. Ein terminales Ergebnis
erreichte die Factory nicht. Die vorhandene Ersatzkontext-Logik konnte nur
**vor** der Zustellung gescheiterte Fortsetzungen übernehmen.

Die abgerufenen Protokolle enthalten diese Wiederaufnahmephase, aber keinen
Session-Lösch- oder Speicherwechselvorgang. Eine konkrete Behauptung über
den früheren Lösch-/Migrationsauslöser lässt sich daraus nicht ableiten.
Es wurden keine nativen Session-Datenbanken oder fremden Arbeitsbereiche
geöffnet, verändert oder neu angelegt.

## Implementierte Korrektur

- Eigener, exakter Runner-Beleg für bestätigten Sessionverlust **nach einem
  Zustellversuch**; keine Behauptung, dass dieser Prompt ungesendet war.
- Aktive native Ausführungen und Recovery-Claims verhindern einen Ersatz;
  fehlgeschlagene Beobachtungen bleiben Beobachtungsfehler.
- Verlustbeleg wird vor weiteren nativen Abfragen dauerhaft gespeichert.
  Wiederholte Ergebniszustellung nach Runner-Neustart nutzt dieselbe Request-ID.
- Factory beendet eine Compaction der verlorenen Quelle und versiegelt deren
  Promptzulauf, ohne Zustellungen oder Berechtigungen zu erfinden.
  Vorhandene Queue-Einträge und ihr tatsächlicher Zustellstand bleiben erhalten.
- Vorhandene Archiv-Outbox und bereits gespoolte Dateien werden weiter
  zugestellt. Danach keine weiteren Scans der verlorenen Quelle.
  Fehlende Historie wird **nicht** als vollständig archiviert markiert.
- Ein automatischer Recovery-Eigentümer ersetzt den aktuellen Command
  transaktional. Aktueller Ausführungszeiger, Runner, Stream und Ownership-Epoch
  verhindern doppelte Ersatzaufträge.
- Neuer nativer Kontext im **gleichen** erhaltenen Arbeitsbereich, mit
  vollständigen Folgeanweisungen, aktuellem historischen Auftrag und
  unbeantworteten Fragen als Daten. Keine Wiederholung alter externer Aktionen,
  keine Übernahme alter Review-Freigaben, keine fingierten Nutzerantworten.
- Vorhandener Pfad für sicher ungesendete Fortsetzungen bleibt erhalten.
  Derselbe Modellauflösungsweg und unveränderte Workspace-Spezifikation gelten
  für beide Fälle.

## Windows-Teststart

`scripts/test-gui-windows.ps1` richtet den kurzen Arbeitsverzeichnis-Alias
bereits vor `VsDevCmd.bat` ein. Fehlende `SystemDrive`-/`ProgramData`-Variablen
isolierter Runner werden prozesslokal aus dem ausführenden PowerShell-Pfad
bzw. der Windows-Konfiguration aufgelöst.

Git kanonisiert Testpfade; reine Laufwerks-Aliase verhindern deshalb nicht
`fatal: '$GIT_DIR' too big`. Native Fixtures erhalten ein eigenes, physisch
kurzes temporäres Verzeichnis, das nach dem Lauf entfernt wird. Projektpfade,
Benutzerkonfiguration und Arbeitsstand werden nicht verschoben.

Aufruf bei deaktivierter PowerShell-Skriptausführung:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/test-gui-windows.ps1 -TestFilter <Filter> [-Package <Crate>] [-Library]
```

Die Ausführungsfreigabe gilt nur für diesen Prozess, nicht systemweit.

## Tatsächlich ausgeführte Prüfungen

- Desktop: `opencode_transcript_wraps_long_lines_inside_the_intent_tab`:
  **1 bestanden**. Prüft schmale/breite Ansicht, Prosa, Code, Tabellen,
  Toolausgabe, Textgrenzen und horizontales Scrollen.
- Runner: `agent::tests::`: **22 bestanden**, zunächst ein Git-Fixture-Fehler
  (`$GIT_DIR too big`). Nach Korrektur des Teststarters bestand auch der
  betroffene Test
  `new_chat_resolves_runner_main_and_delivers_without_intent_preparation_or_factory_metadata`.
- Runner: `worker_session_lost`: **2 bestanden**; Ergebniszustellung mit
  verlorenem HTTP-Beleg, Journal-Neustart, Erhalt von Dateien und Outbox,
  keine zusätzlichen nativen Aufrufe, keine fingierte Archivvollständigkeit,
  kein Verhungern anderer Archivaufträge.
- Runner: `connection_hiccup_preserves_confirmed_execution_and_never_reposts`:
  **1 bestanden**; wiederholte fehlende Session, aktive/unlesbare
  Recovery-Claims und unveränderte Zustellgrenzen.
- Core: `worker_session_lost`: **1 bestanden**.
- Factory: datenbankfreie `stateless_`-Logiktests:
  **349 bestanden**.
- Factory: `stateless_continuation_assignment`: **1 bestanden**;
  wiederholte Recovery-Versuche und geänderte Runner-/Stream-/Epoch-Zuordnung.

Logs liegen unter `.factory/yolo-702-*.log`.
Keine PostgreSQL-Testdatenbank und kein Factory-Dienst wurden gestartet.
Journal-Tests verwenden ausschließlich lokale temporäre SQLite-Fixtures.
Kein vollständiger Preflight: Im Runner-Profil ist kein funktionsfähiger
Python-Runtime registriert; der vorhandene `python`-Alias scheiterte beim Start.

## Weiterer Factory-Ablauf

Die Reparatur ist Quellcode im zugewiesenen Worktree, kein Update des laufenden
Runners oder Factory-Servers. YOLO-702 wurde über kein Live-API umgeschaltet
und keine Session blind ersetzt. Review muss die Reparatur und den vorhandenen
Umbruchstand prüfen. Die kontrollierte Live-Wiederaufnahme benötigt danach die
geprüfte Runner-/Factory-Version; Integration und ein etwaiges späteres
Deployment gehören den nachfolgenden Rollen.

Ein rein lesender `git diff --stat` meldete in diesem Worktree:
`fatal: unable to read 4af33c89cb7460025d74454c5611d89f247e8fad`.
Es wurden deshalb weder Objekt-/Index-Reparaturen noch Commits vorgenommen.
Die Factory muss ihre Snapshot-Bereitstellung mit diesem konkreten Objektfehler
abgleichen. Dateien und Testresultate bleiben hier erhalten.

Kein Push, Merge, Branchwechsel, Tag-Eingriff oder Deployment wurde ausgeführt.

## Nacharbeit: ausdrückliche Betriebsentscheidung

Bei der erneuten Prüfung meldete der Windows-Runner weiterhin für denselben
Command `a5889998-4f60-4f76-a739-3c15b409bf6b` die Session-/Archivschleife
bis zum abgerufenen Zeitpunkt `1797978299490`. Die Quellcode-Reparatur ist
damit nicht als bereits aktive Betriebsreparatur zu behandeln.

Auf die konkrete Frage nach einer begrenzten Aktivierung der Reparatur im
laufenden Runner und Factory-Server entschied der Nutzer ausdrücklich:
**„Verbot beibehalten“**. Gewählt wurde:

> Nur den vorhandenen geprüften Arbeitsstand an die Factory übergeben.
> Live-Wiederaufnahme wartet auf einen separat freigegebenen Betriebsschritt.

Diese spätere Entscheidung begrenzt den ursprünglichen Auftrag:
In diesem Lauf keine Live-Aktivierung außerhalb des Worktrees, keine erneute
Promptzustellung und kein direkter Merge. Der vorhandene Arbeitsstand samt
Testergebnissen geht erneut in den vorgesehenen Factory-Review.
Eine erfolgreiche Live-Wiederaufnahme oder Integration wird hier nicht behauptet.
Die Live-Wiederaufnahme bleibt dem separat freizugebenden Betriebsschritt
vorbehalten; Integration bleibt bei der dafür vorgesehenen Factory-Rolle.

In dieser Nacharbeit wurden keine Implementierungen oder erfolgreichen Tests
wiederholt. Geändert wurde ausschließlich diese Übergabenotiz; die erneute
Prüfung verwendete lesende Factory-/Runner-Diagnosen.
