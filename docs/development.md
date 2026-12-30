# Factory-Entwicklungsstand starten

## Windows: Builds trotz laufender lokaler Dienste

Die Desktop-GUI startet `factory-runner`, `factoryd` und ein vorhandenes
`opencode` aus privaten, nach Dateiinhalt getrennten Laufzeitkopien statt direkt
aus dem Cargo-Ausgabeverzeichnis. Dadurch kann `cargo build` die ursprünglichen
EXE-Dateien ersetzen, während die von der GUI gestarteten Dienste weiterlaufen.
Ein Dienst übernimmt einen neuen Build bei seinem nächsten Start; eine laufende
Instanz wird dafür nicht automatisch beendet. Paketierte Versionen verwenden
weiterhin ihre eingebettete Laufzeit.

Falls eine ältere GUI oder ein manuell aus `target/debug` gestarteter Runner die
Meldung `failed to remove file ... factory-runner.exe` / `Zugriff verweigert
(os error 5)` verursacht: die betreffende Instanz regulär beenden und erneut
bauen. Die GUI selbst muss vor dem Neubau ihrer eigenen EXE ebenfalls geschlossen
werden. Administratorrechte oder das Löschen des gesamten `target`-Verzeichnisses
sind dafür nicht erforderlich.

## Schnellstart: lokal die Oberfläche ausprobieren

Im Repository drei Terminals öffnen:

```sh
# Terminal 1: Server laufen lassen
bash scripts/dev-local.sh server

# Terminal 2: Desktop-Oberfläche
bash scripts/dev-local.sh gui

# Terminal 3 (optional): lokalen Runner anzeigen
bash scripts/dev-local.sh runner
```

Das Skript baut die benötigten Programme, erzeugt einmalig einen gemeinsamen
Zugangstoken und verwendet `127.0.0.1:17432`. Testdaten und Token liegen unter
`.factory-data/local-test/` und bleiben nach einem Neustart erhalten. Bereits
gesetzte `FACTORY_TOKEN`-/`FACTORY_TOKEN_FILE`-Werte werden für diesen isolierten
Test überschrieben. Der bestehende Server auf Port 7432 wird nicht verwendet.

Ein JSON-Verbindungstest ist `bash scripts/dev-local.sh snapshot`.
`factoryd` startet immer ein separates OpenCode mit persistentem Zustand, auch
beim Start über `dev-local.sh server`. `runner` startet sein eigenes
OpenCode. Beide benötigen das Binary **2.4.1** im `PATH` oder als
`FACTORY_OPENCODE_BIN=/pfad/zu/opencode`. Persönliche OpenCode-Konfiguration
und Logins werden nicht übernommen. In der GUI den Zugang unter
**Factory-Einstellungen → Modell-Anbieter** verbinden. Das automatisch
gewählte Standardmodell lässt sich unter **Default-Modelle** ändern.
Siehe [verwaltetes OpenCode](managed-opencode.md).

Bei direktem `cargo run --bin yoloforge` werden Server und Token nicht automatisch
angelegt. Dafür den manuellen Startablauf weiter unten verwenden.

Beim Beenden (Ctrl-C, SIGTERM, Stop über die GUI) gibt der Runner seine
Registrierung frei, sodass eine neue Instanz sofort übernehmen kann. Wurde er
hart beendet oder war die Factory nicht erreichbar, bleibt die vorherige
Registrierung bis zu 60 Sekunden nach ihrem letzten Heartbeat belegt. Der Runner
wartet bei `RunnerConflict` und versucht die Anmeldung automatisch alle drei
Sekunden erneut. Solange die Registrierung fehlt, startet er keine Aufträge.

## Auftragsdetails und Factory-Verlauf

`5` → Auftrag auswählen → `Enter` öffnet die schreibgeschützte Detailansicht.
`Tab`/`Shift-Tab` bzw. links/rechts wechseln zwischen Übersicht, vollständigem
Prompt, gespeichertem Ausführungsprofil, Factory-Ereignissen und Sessionauszug. Hoch/runter,
Bild auf/ab und Home scrollen; `Esc` kehrt zur Liste zurück.

Die Übersicht zeigt Runner, Stream, Ownership-Epoche, deterministische Session-/
Nachrichten-ID, den zuletzt bestätigten Workspace-Pfad, Fortschritt und Ergebnis.
Profil und Prompt stammen aus dem unveränderlichen Auftrag, nicht aus einem
nachträglich bearbeiteten Projektprofil.

Die Ereignisansicht liest den dauerhaften Factory-Eventstream seitenweise ab
Cursor 0 und folgt neuen Ereignissen im Hintergrund. Sie filtert nach Auftrag
einschließlich seiner Fragen und Pause-/Resume-Kontrollen. Die letzten 256
passenden Ereigniszusammenfassungen bleiben im Speicher (neueste zuerst);
Gesamtzahl und Cursor machen die Begrenzung sichtbar. Zusammenfassungstexte
sind auf 400 Zeichen gekürzt. Das Eventarchiv selbst wird nicht gekürzt.
Netzwerkfehler behalten Anzeige und Cursor; bei Wiederverbindung wird dort
weitergelesen. Schließen beendet nur den lesenden Hintergrundtask.

Die zusätzliche Seite **Sessionauszug** zeigt gespeicherte OpenCode-Nachrichten
und textuelle Toolausgaben. `p`/`n` wechselt die Nachricht; zunächst wird die neueste
angezeigt. Erfassungszeit, Quellrevision und Kürzungsmarker bleiben sichtbar.
Der Runner liest während seiner Verarbeitung die neuesten bis zu 32 Nachrichten,
begrenzt auf 8 KiB Text je Nachricht und 128 KiB insgesamt. Ältere Nachrichten
oder nicht dargestellte Inhalte werden ausdrücklich markiert. Toolname, Status,
Input, Textausgabe und Fehler werden übernommen; Provider-Zustand, binäre Inhalte
und Dateianhänge werden nicht eingebettet. Dies ist ein begrenzter aktueller
Auszug, noch kein vollständiges, historisch wachsendes Chat-/Tool-Archiv.

Der Auszug wird vor der Übertragung im Runner-Journal gespeichert und vor dem
Auftragsabschluss an Factory geliefert. Netzwerkfehler, ungültige/zu große
OpenCode-Antworten oder leere Projektionen überschreiben keinen vorhandenen
Runner-Auszug. Der Zeitstempel kann dann älter als das Auftragsergebnis sein;
er ist kein Vollständigkeitsnachweis. Nach Abschluss werden keine weiteren
OpenCode-Nachrichten automatisch nachgeladen. Factory hält den letzten Auszug
in SQLite (Schema v5), separat vom Eventlog und Hauptsnapshot. Lesen erfordert
keine aktive OpenCode-Verbindung. Vorhandene alte Aufträge werden nicht rückwirkend
importiert. Server und Runner gemeinsam aktualisieren.

## Stream-Steuerung und Pausewunsch

CLI: `yoloforge stream pause <ID> --expected-revision <REV>` bzw.
`yoloforge stream resume <ID> --expected-revision <REV>`; beide unterstützen
`--request-id` für identische Wiederholung.

SQLite-Schema v4 speichert den Pausewunsch atomar mit Revision und Event.
`requested` bedeutet noch keine Pause. Der Runner prüft den Wunsch vor seinem
nächsten Agent-Schritt und vor der Fragezustellung. Ein bereits laufender Schritt
oder HTTP-Aufruf kann noch fertig werden. Neue Aufträge und neue Frageantworten
werden während des Holds abgewiesen; bereits gespeicherte Antworten bleiben erhalten.

Vor Prompt-Übergabe bestätigt der Runner `held_before_execution` (Stream `paused`).
Nur dieser Hold kann ausdrücklich freigegeben werden. Ohne aktiven Auftrag hält
Pause lediglich das Scheduling an. Bei laufender/unklarer Prompt-Zustellung
journaliert der Runner einmalig die Interrupt-Absicht und versucht OpenCodes
`interrupt?resume=false`. Auch bei HTTP-Erfolg bleibt der Zustand
`interrupt_unverified` (Stream `blocked`): Das ist kein Nachweis, dass alle
Kindprozesse beendet sind. Nach verlorenem Ergebnis oder Runnerneustart wird der
Interrupt nicht blind wiederholt. Solche Streams bleiben reserviert; Resume,
Ownership-Transfer und ein neuer schreibender Auftrag sind gesperrt.

Noch offen sind Prozesscontainment, bestätigte Pause laufender Ausführungen,
Session-Fortsetzung und ein expliziter Recovery-Workflow. Neue Factory-Versionen
auf Server und Runner gemeinsam ausrollen; alte Runner beachten Holds nicht.

F-101 liefert einen ersten ausführbaren Verbindungsdurchstich: `factoryd`, zwei
Runner und mehrere Clients. Der OpenCode-Adapter prüft Version 2.0.27 und
unterstützt inzwischen auch Session-Anlage, Prompt-Zustellung und Wiederabgleich.
F-102 ergänzt persistente Projekte, Tickets, Streams und Aufträge mit SQLite,
Revisionsschutz, Request-Deduplizierung und dauerhaftem Eventlog. Der erste
Runner-Auftrag prüft die OpenCode-Bereitschaft mit lokalem persistentem Journal.
F-105 ergänzt Worktrees und Ausführungsprofile; der erste F-106-Durchstich führt
schreibende Agentenaufträge aus und übernimmt nach Runner-Neustart deren Ergebnis.

## Crates

| Crate | Inhalt |
| --- | --- |
| `factory-core` | Typisierte IDs, Revision, fachliche Zustände und Heartbeat-Grenzen |
| `factory-protocol` | Versionierte JSON-Verträge; optionaler gemeinsamer HTTP-Client |
| `factory-opencode` | HTTP-Adapter für Status, Sessions, Prompt und Verlauf mit nativer Service-Anmeldung |
| `factoryd` | Axum, PostgreSQL-Projekte/Tickets, Eventlog und Live-Runner-Registry |
| `factory-runner` | Heartbeats, Journale, Git-Worktrees und OpenCode-Ausführung/Wiederabgleich |
| `factory-cli` | Kommandozeilenprogramm `yoloforge` für Automatisierung und JSON-Ausgabe |

## Build und Tests

### Windows: Desktop-GUI mit GNU-Toolchain

Die GUI baut SDL3 aus den Quellen. Für `x86_64-pc-windows-gnu` werden neben
Rust auch GCC, CMake und MinGW Make benötigt. In der **MSYS2-MINGW64-Shell**
die passenden Pakete installieren:

```sh
pacman -S --needed mingw-w64-x86_64-gcc mingw-w64-x86_64-cmake mingw-w64-x86_64-make
```

Beim Build aus PowerShell muss das MINGW64-Binärverzeichnis im `PATH` stehen
(bei der Standardinstallation `C:\msys64\mingw64\bin`):

```powershell
$env:Path = "C:\msys64\mingw64\bin;$env:Path"
cmake --version
mingw32-make --version
cargo build --locked -p factory-gui --bin yoloforge-gui
```

`no valid generator found for GNU toolchain` bedeutet, dass Cargos CMake-Anbindung
kein passendes Make-Programm findet. `mingw32-make.exe` muss zusammen mit
`cmake.exe` und `gcc.exe` aus derselben MINGW64-Installation erreichbar sein.
Die Windows-Release-Builds in CI verwenden MSVC.

### Eingebettetes PostgreSQL und Tests

Das Factory-Binary enthält PostgreSQL 16.16.0 für sein Build-Ziel:
Linux x86-64/ARM64, macOS x86-64/ARM64 oder Windows x86-64 (MSVC).
`crates/factoryd/build.rs` lädt das festgelegte Archiv beim Build, prüft dessen
SHA-256 aus `postgres/bundles.sha256` und bindet es mit `include_bytes!` ein.
Downloads werden unter `$CARGO_HOME/factory-postgres` (sonst `~/.cargo/factory-postgres`)
zwischengespeichert. Für Offline-Builds kann `FACTORY_POSTGRES_ARCHIVE` auf das
passende lokale Archiv zeigen; die gleiche Prüfsummenprüfung bleibt aktiv.
Zur Laufzeit werden keine PostgreSQL-Dateien heruntergeladen. Die mitgelieferten
Lizenz- und Dependency-Notices bleiben im entpackten Installationsverzeichnis.

Factory-Store-Tests benötigen `TEST_DATABASE_URL` zu einer ausschließlich für
Tests bestimmten PostgreSQL-16+-Datenbank. `Store::open_test` legt pro temporärem
Fixture-Pfad ein eigenes `factory_test_*`-Schema an; erneutes Öffnen desselben
Pfades verwendet dasselbe Schema. Die Schemas bleiben für die Diagnose erhalten.
Zum Aufräumen die dedizierte Testdatenbank neu erstellen. `DATABASE_URL` wird
von diesen Tests nicht als Ersatz verwendet. Bei Docker mindestens
`--shm-size=256m` setzen; das Standardlimit von 64 MiB genügt nicht für die
parallelen Schema-/Abfrageprüfungen. Nach umfangreichen Testserien eine neue
Testdatenbank verwenden, statt unbegrenzt Diagnoseschemas anzusammeln.

```sh
cargo build --workspace --locked
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all -- --check
python3 -u scripts/smoke-foundation.py
```

Der Prozess-Smoke-Test startet eigene Dienste auf einem freien Loopback-Port und
räumt diese wieder auf. Er prüft zwei Runner, zwei unabhängige CLI-Clients sowie
die Runner-Wiederanmeldung nach Server-Neustart. Die HTTP-Integrationstests prüfen
Authentifizierung, Versionskonflikte, JSON-Fehler, konkurrierende Runner-Instanzen
und abgewiesene Heartbeats mit ungültiger Registrierungs-ID.
Zusätzlich werden CLI-Mutationen, Wiederholungen nach Neustart,
konkurrierende PostgreSQL-Verbindungen, Schema-Versionsprüfungen und atomarer
Rollback bei einem absichtlich fehlschlagenden Event-Insert geprüft. Die
Store-Tests verwenden getrennte Testschemas. Prozess-Smoke-Skripte können ohne
`DATABASE_URL` eingebettete Cluster unter ihren temporären `--database`-Präfixen
verwenden. Ergebnisse der PostgreSQL-Verifikation und der vorbereitete
`rs9tm`-Rollout stehen in [postgres-verification.md](postgres-verification.md).

### Desktop: Intent-Archiv

Die Desktop-GUI fordert `GET /v1/desktop/snapshot?paged_intents=true` an.
Ältere Clients ohne Opt-in erhalten weiter den bisherigen Snapshot. In der
schlanken Variante fehlen die vollständigen archivierten Tickets. Kleine
Verweise bleiben für Sessions und kürzlich abgeschlossene Intents in
der Übersicht erhalten. Commands und die OpenCode-Historie ändern sich nicht.

`GET /v1/desktop/projects/{id}/intent-archive` liefert bis zu 50 Zeilen, neueste
zuerst, mit Cursor (`before_time`, `before_id`). `q` sucht unabhängig von den
geladenen Seiten in Titel, Intent-Titel, Nummer, Beschreibung und Prompt. Die
GUI lädt beim Scrollen nach und ruft `/v1/tasks/{id}` erst zum Öffnen auf.
Offline durchsucht sie nur die während dieser GUI-Verbindung geladenen,
lokal vorgehaltenen Zeilen. Es gibt keine automatische Löschung.

Optional gegen das bereits angemeldete OpenCode-Labor:

```sh
python3 -u scripts/smoke-foundation.py \
  --opencode-registration spikes/opencode/.runtime/registration.json
```

Die Foundation-Tests starten keine Agenten und nutzen keine Modellkontingente.
Der existierende OpenCode-Container wird dabei weder neu gestartet noch verändert.

Echter schreibender Agententest im bereits angemeldeten Labor (zwei Modellaufrufe):

```sh
python3 -u scripts/smoke-agent.py
```

Der Test kopiert die gebauten Factory-Binaries in den bestehenden Ubuntu-24.04-
Container und verwendet zwei Runner, temporäre Repositories und eigene Sessions.
Er prüft parallele Agenten, echte Dateiänderungen, Python-Validierung, Agentenfragen,
Permissions und einen Factory-/Runner-Neustart während laufender Shelltools.
Die Antworten auf Agentenfragen werden bei gestoppten Runnern gespeichert und
erst nach einem weiteren Factory-Neustart zugestellt. Konto und Lab-Volume bleiben
erhalten. Python 3 ist im aktuellen Lab-Dockerfile enthalten; ältere behaltene
Container benötigen das Paket ebenfalls. Der Test ist kein Remote-SSH-Nachweis.

## Manuell ausprobieren

Die folgenden Beispiele verwenden `CARGO_BIN_DIR`. In jedem Terminal aus dem
Repository setzen (berücksichtigt auch einen globalen Cargo-Buildordner):

```sh
export CARGO_BIN_DIR="$(python3 scripts/cargo_paths.py)"
```

Für diese Entwicklungsstufe verwenden Server, Runner und Client denselben zufälligen
Token. Folgendes erzeugt einmalig eine nur für den Benutzer lesbare lokale Datei;
eine vorhandene Datei wird nicht überschrieben:

```sh
python3 - <<'PY'
import os, secrets
fd = os.open('.factory-dev.env', os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
with os.fdopen(fd, 'w') as f:
    f.write('export FACTORY_TOKEN=' + secrets.token_hex(32) + '\n')
PY
```

Terminal 1, aus dem Repository:

```sh
source .factory-dev.env
"$CARGO_BIN_DIR/factoryd"
```

Ist `DATABASE_URL` gesetzt, verwendet die Factory ausschließlich diese Verbindung.
Eine leere, ungültige oder nicht erreichbare Verbindung führt zum Startfehler.
Ist die Variable nicht gesetzt, entpackt und startet die Factory das mitgelieferte
PostgreSQL als eigenen Prozess. Es lauscht ausschließlich auf `127.0.0.1` mit
automatisch gewähltem Port und zufälligem, persistentem Passwort.
`--database /pfad/factory` bestimmt den Präfix der lokalen Hilfsdateien
(MCP-Schlüssel, Push-Konfiguration, Projekt-Synchronisation) und der lokalen
PostgreSQL-Instanz; Standard ist `.factory-data/factory`.
Die Instanz liegt dann in `.factory-data/factory.postgres`: Cluster in `data`,
Zugangsdaten in `password`, Diagnose in `postgres.log`. Beim normalen Beenden
des letzten Store-Pools wird PostgreSQL gestoppt; Daten und Passwort bleiben.
Eine Besitzsperre verhindert zwei Factory-Prozesse auf demselben lokalen Cluster.
Nach einem Prozessabbruch wird eine zurückgebliebene Instanz beim nächsten Start
mit `pg_ctl` beendet und mit denselben Daten neu gestartet. Durability bleibt
aktiv (`fsync`, `full_page_writes`, `synchronous_commit`).
Ein bestehender Cluster einer anderen PostgreSQL-Hauptversion wird nicht
automatisch verändert, sondern verursacht einen Startfehler.
Beim Start wird ein leeres Zielschema initialisiert. Ein nicht unterstützter
Schema-Stand führt zum Startfehler; Altdaten werden ausschließlich extern importiert.

`FACTORY_DB_POOL_SIZE` begrenzt die gepoolten Verbindungen pro Factory-Instanz
(Standard 8, erlaubt 2–64). Die Hälfte ist für Lesezugriffe reserviert.
Verbindungen werden bedarfsgerecht aufgebaut; das Ausleihen wartet maximal
30 Sekunden. Auch das Erlangen der Schreibsperre ist auf 30 Sekunden begrenzt.
Live-Runner-Daten liegen in einem eigenen, über den Pool geteilten Runtime-Schema
pro Instanz. Beim normalen Schließen des Pools wird dieses Schema entfernt.

Terminal 2:

```sh
source .factory-dev.env
"$CARGO_BIN_DIR/factory-runner" \
  --id 78d15fe6-56c2-47bd-b367-14833c384a71 \
  --name Laptop --location local \
  --opencode-registration "$HOME/.local/state/opencode/service.json"
```

Für das isolierte Labor stattdessen dessen `.runtime/registration.json` angeben.
Ohne `--opencode-registration` bleibt der Runner verbunden und meldet OpenCode
als `not_configured`. Eine fehlende, ungültige oder nicht erreichbare Registrierung
führt zu `unavailable`; eine andere OpenCode-Version zu `unsupported`.
Die Datei wird bei jedem Heartbeat neu gelesen, damit geänderte Endpunkte auffallen.

Terminal 3 und beliebig weitere:

```sh
source .factory-dev.env
"$CARGO_BIN_DIR/yoloforge"
```

`q`, Esc oder Ctrl+C beendet die Oberfläche; die Runner bleiben eigenständige
Prozesse. Ohne interaktive Oberfläche:

```sh
"$CARGO_BIN_DIR/yoloforge" --snapshot
```

## Projekte und Tickets verwalten

In einem Terminal mit geladenem `FACTORY_TOKEN`:

```sh
"$CARGO_BIN_DIR/yoloforge" project create \
  --name yoloforge --repository git@github.com:farion/yoloforge.git
"$CARGO_BIN_DIR/yoloforge" project list
```

`project create` speichert Metadaten; es klont noch kein Repository und prüft
keinen Hosting-Zugang. Die zurückgegebene Projekt-ID für Tickets verwenden:

```sh
"$CARGO_BIN_DIR/yoloforge" ticket create \
  --project <PROJEKT-ID> --title 'SSH-Verbindungsprofil einrichten' \
  --description 'Host, Benutzer und Schlüssel im Client auswählen' \
  --acceptance-criteria 'Die Verbindung über einen vorhandenen SSH-Tunnel funktioniert' \
  --priority 2
"$CARGO_BIN_DIR/yoloforge" ticket list --project <PROJEKT-ID>
"$CARGO_BIN_DIR/yoloforge" ticket update <TICKET-ID> --expected-revision 1 --status ready
```

Priorität: 0 niedrig, 1 normal, 2 hoch, 3 dringend. Neue Tickets beginnen in
`backlog`. Statuswerte: `backlog`, `ready`, `in_progress`, `blocked`, `review`,
`done`, `cancelled`. Statusänderungen sind derzeit manuelle Ticketpflege und
starten keine Agenten. Update-Optionen umfassen auch Titel, Beschreibung,
Akzeptanzkriterien und Priorität; ausgelassene Felder bleiben erhalten.

Jede Mutation gibt ihre Request-ID auf stderr aus. Bei unklarer Antwort dieselbe
Operation mit denselben Argumenten und `--request-id <ID>` erneut senden.
Eine erfolgreiche Wiederholung liefert das ursprüngliche Ergebnis zurück und
erzeugt kein zusätzliches Ereignis – auch nach Server-Neustart. Diese Antwort
kann älter als der inzwischen weiterbearbeitete Ticketstand sein. Dieselbe ID
mit anderer Payload führt zu HTTP 409 `request_conflict`.

Ein Update mit veralteter `--expected-revision` führt zu HTTP 409
`revision_conflict` und liefert die aktuelle Revision. Zustand neu laden und
bewusst zusammenführen; die CLI überschreibt den Konflikt nicht automatisch.

```sh
"$CARGO_BIN_DIR/yoloforge" events --after 0
```

Dies liefert eine JSON-Seite mit höchstens 100 Ereignissen und `next_cursor`.
Mit dem zurückgegebenen Cursor weitere Seiten abrufen. Die HTTP-Route akzeptiert
zusätzlich `limit` von 1 bis 500. Das ist noch kein SSE-Abonnement.

## Streams und Runner-Aufträge

```sh
"$CARGO_BIN_DIR/yoloforge" stream create --project <PROJEKT-ID> \
  --goal 'Aufgabe umsetzen' --runner <RUNNER-ID> --ticket <TICKET-ID>
"$CARGO_BIN_DIR/yoloforge" stream list
"$CARGO_BIN_DIR/yoloforge" stream check <STREAM-ID> --expected-revision 1
"$CARGO_BIN_DIR/yoloforge" commands --stream <STREAM-ID>
```

`--ticket` kann mehrfach angegeben werden. Tickets müssen zum Projekt gehören
und können derzeit nur einem Stream zugeordnet sein. Zuordnung und Runner sind
in dieser Version unveränderlich. Offline-Runner dürfen als Ziel eingetragen
werden; ihre Aufträge warten persistent auf die Wiederverbindung.

`stream check` reiht `check_open_code` ein. Pro Stream ist höchstens ein Auftrag
offen. Zustände: `pending` → `accepted` → `succeeded` oder `failed`. Ohne
konfigurierten OpenCode-Dienst schlägt die Prüfung mit `not_configured` fehl.
Der Stream wird bei Erfolg `idle`, andernfalls `blocked`; Tickets werden durch
diese Diagnose nicht automatisch abgeschlossen. Jede Stream-Zustandsänderung
erhöht seine Revision: vor einem weiteren Auftrag den aktuellen Stand laden.

Runner speichern Empfang, stabile Request-IDs und Ergebnisse standardmäßig in
`.factory-data/runner-<RUNNER-ID>.sqlite3`; `--journal <PFAD>` überschreibt dies.
Ein Dateilock verhindert parallele Nutzung desselben Journals. Das Journal ist
an Server-URL und Runner-ID gebunden. Bei Neustarts denselben Pfad verwenden.
Persistierte Ergebnisse werden erneut gemeldet, bis der Server sie bestätigt.
Die schreibgeschützte Diagnose darf nach einem Absturz vor Ergebnis-Commit
wiederholt werden. Das ist keine Exactly-once-Garantie für externe Seiteneffekte;
Agentenaufträge verwenden den unten beschriebenen `unknown`-Abgleich.

Aufträge werden im Heartbeat-Zyklus abgefragt, ein Auftragsschritt pro Zyklus.
Offene Aufträge werden innerhalb der ersten 16 Queue-Einträge reihum verarbeitet,
damit mehrere externe Agenten parallel laufen können. Polling, Ack und Ergebnis benötigen die aktuelle Runner-Registrierung;
zusätzlich prüft die Datenbank Runner-Zuordnung und Ownership-Epoch. Ein
Verbindungsabbruch überträgt keinen Stream an einen anderen Runner.

## Lokale Git-Worktrees pro Stream

Auf jedem Ausführungsort werden vorhandene Git-Repositories explizit den
Factory-Projekten zugeordnet. Eine JSON-Datei, etwa `repositories.json`:

```json
{
  "<PROJEKT-ID>": "/home/USER/src/yoloforge"
}
```

Den Runner mit der bestehenden ID und seinem bestehenden Journal starten:

```sh
"$CARGO_BIN_DIR/factory-runner" --id <RUNNER-ID> --name laptop \
  --repositories /pfad/repositories.json \
  --workspace-root /home/USER/factory-workspaces
```

Der Runner liest die Zuordnungsdatei bei jeder Vorbereitung neu. Neue Worktrees
liegen neben dem Journal unter `w/<STREAM-ID>`, wenn das Journalverzeichnis
bereits die Runner-ID als Namen trägt, sonst unter `w-<RUNNER-ID>/<STREAM-ID>`.
Vorhandene Verzeichnisse `workspaces-<RUNNER-ID>` werden unverändert weiterverwendet.
Der Desktop-Runner legt den Build-Cache neben diesen Arbeitsverzeichnissen ab.
Runner und Projekt bestimmen das Cache-Verzeichnis, Worktree, Plattform,
Toolchain-Dateien und Lockfile zusätzlich den Cargo-Zielpfad.
Mit `--workspace-root` liegen sie direkt unter `<ROOT>/<STREAM-ID>`. Ein bereits
geplanter Stream behält Repository, Root, Branch und Ausgangs-Commit; geänderte
Zuordnungen führen zum Fehler statt zur stillen Verschiebung.

```sh
"$CARGO_BIN_DIR/yoloforge" stream list
"$CARGO_BIN_DIR/yoloforge" stream prepare <STREAM-ID> --expected-revision <AKTUELLE-REVISION>
"$CARGO_BIN_DIR/yoloforge" commands --stream <STREAM-ID>
```

Vor Git-Schreiboperationen speichert der Runner einen Plan in Journal-Schema v2.
Die Migration erhält alte Diagnose-Aufträge und unbestätigte Ergebnisse.
Nach Unterbrechung gleicht er Pfad, Git-Repository, Branch und Checkout mit dem
Plan ab. Ein sauber angelegter Worktree kann übernommen werden. Ein bereits
bestätigter Worktree darf Änderungen enthalten; Wiederholung setzt diese nicht
zurück. Bestehende fremde Pfade/Branches, verschwundene bestätigte Worktrees und
uneindeutige teilweise Checkouts führen zu `workspace_error` und Stream `blocked`.
Es gibt kein automatisches `reset`, `clean`, Löschen oder Überschreiben.

Git läuft ohne Shell und ohne Hooks; einzelne Aufrufe haben fünf Sekunden Timeout.
Bei Fehlern bleiben Branch, Pfad und Plan zur Untersuchung erhalten. Nach der
Korrektur einen neuen `stream prepare`-Auftrag mit aktueller Revision senden.
Die Wiederholung derselben Request-ID liefert weiterhin das ursprüngliche
Auftragsergebnis. Große Checkouts sowie projektspezifische Filter/Submodule sind
noch kein verifizierter Ausführungspfad.

## Ausführungsprofile und schreibende Agenten

Das Projektprofil enthält Toolchain-Hinweise, Start-/Testbefehle und das am
Ausführungsort verfügbare Modell. `configure` ersetzt das gesamte Profil mit
Revisionsschutz; ausgelassene Textoptionen werden leer:

```sh
"$CARGO_BIN_DIR/yoloforge" project configure <PROJEKT-ID> --expected-revision 1 \
  --toolchain 'Rust stable' --test-command 'cargo test --workspace --locked' \
  --start-command 'cargo run -p factoryd' --provider openai --model gpt-6-astra
```

Der Runner benötigt zusätzlich zur Repository-Zuordnung
`--opencode-registration /pfad/service-registration.json`. OpenCode und Runner
müssen denselben absoluten Worktree-Pfad sehen. Ein Host-Runner kann deshalb nicht
einfach den isolierten Lab-Container als Ausführungsdienst für Host-Pfade verwenden.
Die Provider-Anmeldung bleibt beim jeweiligen OpenCode-Service.

Nach erfolgreichem `stream prepare`:

```sh
"$CARGO_BIN_DIR/yoloforge" stream list
"$CARGO_BIN_DIR/yoloforge" stream run <STREAM-ID> --expected-revision <AKTUELLE-REVISION> \
  --prompt 'Implementiere die Aufgabe im Worktree, führe die Tests aus und berichte die Ergebnisse.'
"$CARGO_BIN_DIR/yoloforge" commands --stream <STREAM-ID>
```

Ein Lauf erhält eine eigene OpenCode-Session und einen unveränderlichen Snapshot
des Prompts und Projektprofils. Profile sind Kontext für den Agenten; der Runner
führt deren Shellbefehle nicht separat aus. Ticketinhalte und Projektwissen werden
noch nicht automatisch als Kontext zusammengestellt. OpenCode übernimmt seine
bestehenden Permissions; Factory setzt keine pauschale Freigabe.

### Wiederanlauf und unklarer Ausgang

- Session- und Nachrichten-ID werden deterministisch aus der Command-ID gebildet.
- Der Runner journalisiert die Absicht **vor** Session-Anlage und Prompt-Zustellung.
- Nach unklarer HTTP-Antwort oder Neustart liest er Session, Inbox, exakte Nachricht,
  offene Eingaben, Aktivität und letzten Assistentenbeitrag. Er prüft dabei auch
  Session-Metadaten, Ort, Modell und Promptinhalt.
- Fehlende oder widersprüchliche Daten führen zu `unknown`. Der Auftrag bleibt
  `accepted` und reserviert den Stream; weder Prompt noch Session werden blind neu
  angelegt. Später sichtbare Ergebnisse können den Zustand wieder auflösen.
- Eine inaktive Session allein gilt nicht als Erfolg. Bestätigter Abschluss
  erfordert Session-Erfolg und einen abgeschlossenen Assistentenbeitrag mit `stop`.
- Unterbrochene Ausführung bleibt `unknown`, weil die Stilllegung aller Prozesse
   damit noch nicht verifiziert ist. Der Factory-Pause-Dialog zeigt dies ausdrücklich
   als unbestätigten Interrupt; nur Pre-Execution-Holds lassen sich freigeben.
- `waiting_input` nennt die Zahl offener Fragen/Permissions und die Session-ID.
  Die Fragen werden zusätzlich mit Schema und Herkunft dauerhaft gespeichert;
  Antworten lassen sich über die Factory-CLI zustellen (siehe unten).

Der Runner beendet beim eigenen Herunterfahren keine OpenCode-Session. Ein neuer
Runner mit demselben Journal kann sie nach gültiger Registrierung weiter beobachten.
Nach verlorenen Daten oder entferntem Service wird kein neuer Lauf gestartet, um
einen möglicherweise noch laufenden alten Auftrag zu ersetzen. `unknown` ist
derzeit bewusst kein automatisch auflösbarer Fehlerstatus.

## Agentenfragen und Permissions beantworten

```sh
"$CARGO_BIN_DIR/yoloforge" question list
"$CARGO_BIN_DIR/yoloforge" question list --command <COMMAND-ID>
"$CARGO_BIN_DIR/yoloforge" question answer <FRAGE-ID> \
  --answer-json '{"choice":"meine Antwort"}'
"$CARGO_BIN_DIR/yoloforge" question answer <PERMISSION-FRAGE-ID> \
  --decision once
```

Die JSON-Schlüssel müssen den `key`-Werten des Formularschemas entsprechen.
Für Permissions sind `once`, `always` und `reject` erlaubt. `always` verwendet
OpenCodes dauerhafte Freigabesemantik; Factory entscheidet dies nicht selbst.
Wie andere Mutationen unterstützen Antworten `--request-id` für Wiederholungen.
Ein konkurrierender Client kann eine bereits eingereihte Antwort nicht unbemerkt
ersetzen; eine nicht mehr offene Frage ergibt HTTP 409.

Fragenzustände:

| Zustand | Bedeutung |
| --- | --- |
| `pending` | Offene, beobachtete Frage; kann beantwortet werden |
| `answer_queued` | Antwort dauerhaft gespeichert, noch nicht bestätigt |
| `answered` | OpenCode hat die Antwort bestätigt oder der Formularzustand belegt exakt diese Antwort |
| `rejected` | OpenCode hat die Eingabe mit HTTP 400 zurückgewiesen; korrigierte Antwort auf dieselbe Frage mit neuer Request-ID möglich |
| `unknown` | Frage verschwunden/verändert, Lauf unklar oder Zustellung nicht nachweisbar |

Der Runner prüft vor der Zustellung erneut den exakten Frageinhalt und einen
aktiven OpenCode-Lauf. Er speichert eine Zustellabsicht im lokalen Journal,
bevor er die Antwort sendet. Bei unklarer HTTP-Antwort erfolgt kein zweiter POST.
Ein Formular kann über seinen Detailzustand und die exakt gespeicherte Antwort
nachträglich bestätigt werden. Eine verschwundene Permission beweist keine
erfolgte Freigabe und bleibt bei unbestätigter Zustellung `unknown`.

Ein erfolgreicher leerer Fragenabgleich markiert verschwundene offene Fragen als
`unknown`; Netzwerkfehler gelten nicht als leerer Abgleich. Alte Fragen bleiben
im Snapshot/Eventlog erhalten und werden nicht neu angelegt oder automatisch
wieder freigegeben. Die API synchronisiert höchstens 64 Fragen / 128 KiB pro
Auftrag und akzeptiert Antwortobjekte bis 32 KiB. Android-Antwortdialoge folgen;
Desktop und CLI verwenden denselben revisionsgeschützten Antwortvertrag.

## Persistenzvertrag

- PostgreSQL 16+ mit Foreign Keys und Factory-Schema-Version 61.
  Das vollständige Basisschema liegt in `crates/factoryd/postgres/001_initial.sql`.
  `061_read_indexes.sql` ergänzt die Indizes für Event-Historie und Aktivitätsauswertung.
  Die lokale Persistenz der Runner bleibt unverändert.
- Entity-Änderung, Ereignis und erfolgreiche Request-Antwort werden in einer
  PostgreSQL-Transaktion gespeichert. Ein Fehler rollt alles zurück.
- Snapshot-Projekte, Tickets und `event_cursor` stammen aus derselben
  schreibgeschützten `REPEATABLE READ`-Transaktion. Der globale Store-Mutex ist
  durch einen begrenzten Verbindungspool ersetzt; Leser warten nicht auf die
  Schreibsperre. Schreibende Abschnitte bleiben datenbankseitig serialisiert,
  einschließlich mehrteiliger Read-Modify-Write-Helfer. Ein transaktionaler Event-Zähler verhindert,
  dass Rollbacks Cursor verbrauchen oder später commitende Events übersprungen werden.
  Runner-Verbindungsdaten bleiben separate Live-Daten.
- Fehlgeschlagene Requests werden nicht als erfolgreiche Deduplizierungsantwort
  gespeichert. Erfolgreiche Requests und Events werden derzeit nicht gekürzt.
- Der PostgreSQL-Treiber läuft auf einem eigenen Thread; die synchrone
  Store-Schnittstelle bleibt erhalten.
- Für Factory-Sicherungen PostgreSQL-Werkzeuge wie `pg_dump` verwenden.

### Eigenständiger Import des bisherigen Factory-Stores

`scripts/migrate-factory-store.py` ist eine einzelne, separat kopierbare Datei.
Sie enthält das PostgreSQL-Zielschema 65 und benötigt weder einen Checkout noch
ein Factory-Binary. Unterstützt sind Quellschema 59 und 60. Die reine
Schemaabfrage auf `rs9tm` ergab Version 59 mit 72 Tabellen; deren Spalten und Typen
passen zum eingebetteten Importschema.

Voraussetzungen: Python 3.10+, für den Import zusätzlich
`python3 -m pip install 'psycopg[binary]>=3.2,<4'` und eine erreichbare
PostgreSQL-16+-Datenbank. `DATABASE_URL` benennt ausschließlich das Ziel.
Das Skript startet keine Dienste und provisioniert keinen PostgreSQL-Server.

Für den späteren Rollout die schreibende Factory vor dem finalen Backup anhalten
und bis zum Abschluss der Migration angehalten lassen. Das Skript erledigt
diesen Rollout-Schritt nicht selbst. Beispiel auf `rs9tm` mit bereits vorhandenem,
beschreibbarem Backup-Verzeichnis:

```sh
python3 migrate-factory-store.py backup \
  --source /opt/localbox/yoloforge/data/factory.sqlite3 \
  --output /pfad/zum/backup/factory-before-postgres.db

# DATABASE_URL zuvor auf eine ausschließlich für die Factory bestimmte
# Zieldatenbank setzen. Die Factory davor nicht gegen dieses Ziel starten.
python3 migrate-factory-store.py migrate \
  --source /pfad/zum/backup/factory-before-postgres.db \
  --schema public
```

`backup` nutzt die Backup-API einschließlich committed WAL-Daten und überschreibt
keine vorhandene Datei. Für `migrate` muss das Zielschema leer sein oder noch
nicht existieren; auch ein bereits initialisiertes Factory-Schema wird abgelehnt.
Bei Verwendung eines anderen Schemas muss die spätere Factory-Verbindung dieses
Schema als `search_path` verwenden. Die Quelle bleibt schreibgeschützt.

DDL, Kopieren, Sequenzstände, Event-Zähler und Validierung bilden eine einzige
PostgreSQL-Transaktion. Zeilenzahlen und typisierte SHA-256-Inhaltsprüfungen
verifizieren jede Tabelle einschließlich ihrer ursprünglichen Einfügereihenfolge.
IDs, JSON-Text und Binärdaten werden nicht neu erzeugt oder umformatiert.
Bei Quellschema 59 werden nur die bereits bestehenden Upgrades nachvollzogen:
die gegebenenfalls fehlende Tabelle `project_sync` bleibt leer und
`delivery_retries.next_ms` wird entsprechend der alten Migration 60 auf `0`
gesetzt. Das Skript meldet diese Änderung ausdrücklich.
Fremdschlüssel werden vor dem Commit geprüft; Planner-Statistiken werden aufgebaut.
Erst die abschließende Meldung `COMMITTED` bestätigt den abgeschlossenen Import.
Bei einem Verbindungsfehler während des Commits muss der Zielzustand vor einem
erneuten Versuch geprüft werden; ein nicht leeres Ziel wird niemals überschrieben.

Runner-Journale sowie Git-Repositories, Projekt-Sync-Dateien, MCP-Schlüssel,
OpenCode-Zustand und Push-Konfiguration werden nicht übertragen. Diese lokalen
Dateien gehören weiterhin zu den jeweiligen Diensten und müssen beim späteren
Rollout erhalten bleiben. Insbesondere den bisherigen `--database`-Präfix
beibehalten: Er bestimmt weiterhin die Pfade dieser Hilfsdateien, auch wenn
sein Name noch auf `.sqlite3` endet.

Ein zweiter Runner benötigt eine andere `--id`, etwa
`28a12d68-a711-4533-97bc-d7d7c0e96d03`, und kann mit `--location server` beschriftet
werden. Das setzt nur die Ortsmetadaten, es startet keinen Remote-Prozess.

## Verhalten und API

Für einen tatsächlichen Remote-Host wird der SSH-Tunnel vorerst extern aufgebaut;
`--server http://127.0.0.1:<lokaler-tunnelport>` wählt ihn im Client/Runner aus.
Es gibt noch kein produktives Container-Deployment für `factoryd`.

## Bewusste Grenze dieses Durchstichs

Die Registry enthält nur Live-Verbindungsdaten im Arbeitsspeicher. Ihre Revision
ist kein dauerhafter Event-Cursor. Registrierung überträgt keinerlei Workspace-
Schreibrecht, auch nicht wenn eine alte Runner-Verbindung abgelaufen ist.

Für einen sofortigen Runner-Prozessneustart denselben Prozess nicht doppelt starten:
die alte Live-Registrierung bleibt bis zum Timeout aktiv. Ein kontrolliertes
Deregistrieren mit Prozess-Reconciliation wird mit dem Runner-Lifecycle ergänzt.
