# YoloForge

![YoloForge](yoloforge.jpg)

Repository: https://github.com/farion/yoloforge

Der CLI-Einstieg heißt `yoloforge`. Interne `factory-*`-Crates,
Protokollkennungen und vorhandene Datenpfade bleiben unverändert.
Veröffentlichung: Commit → Tag → Push → GitHub Release.
Die Installation auf dem Server erfolgt ausschließlich durch das Ansible des
Betreibers. Siehe [Deployment](docs/deployment.md).

Persönliche Entwicklungs-Factory zur Verwaltung paralleler OpenCode-Arbeitsstreams.
Ein zentraler Rust-Dienst verwaltet Projekte und Aufgaben; Agenten arbeiten auf
dem Laptop oder Server. Die native [Rust-/egui-GUI](docs/gui.md), die
Desktop-Oberfläche und die Android-App bedienen denselben Zustand.

Die [HTTP-API-Dokumentation mit OpenAPI und lokaler Swagger UI](docs/api/README.md)
liegt unter `docs/api/`.
Der [Upgradeweg über die einmalige Brückenversion](docs/bridge-upgrade.md)
beschreibt die Mindest-Ausgangsversion 0.2.142 und die spätere Quellcode-Bereinigung.
Die [schreibende Chat-Verwaltung](docs/chat-administration.md) beschreibt Werkzeuge,
explizite Freigaben, sichere Reparaturen und die ausgeschlossenen Release-/Deployment-Aktionen.
Die [Datenbank-ER-Modelle für Factory und Runner](docs/database/README.md)
liegen als LAML und SVG unter `docs/database/`.

## Native Desktop-GUI (Linux, macOS, Windows)

```sh
cargo build --locked -p factory-gui -p factory-runner
cargo run --locked -p factory-gui --bin yoloforge-gui
```

### Windows: Neubau bei laufenden lokalen Runnern

Die GUI startet Hilfsprogramme unter Windows aus privaten, inhaltsadressierten
Laufzeitkopien statt direkt aus dem Cargo-Buildordner. Bereits laufende Runner
können so weiterarbeiten, während `cargo build` neue Hilfsprogramme erzeugt.
Die GUI-Programmdatei selbst bleibt während ihrer Ausführung gesperrt; für einen
Neubau der GUI diese zuvor regulär schließen.

Beim ersten Wechsel von einer älteren GUI gilt: Ein bereits aus
`target\debug\factory-runner.exe` gestarteter Runner sperrt diese Datei weiterhin.
Der neue Code kann einen alten Prozess nicht nachträglich auf eine Kopie umstellen.
Bei `failed to remove file ... factory-runner.exe` / `Zugriff verweigert (os error 5)`:

1. Laufende Arbeit beenden lassen und die bisherige GUI regulär schließen.
   Ein unabhängig gestarteter Runner muss ebenfalls regulär beendet werden.
2. In PowerShell prüfen, ob noch ein Runner direkt aus dem Buildordner läuft:
   `Get-CimInstance Win32_Process -Filter "Name = 'factory-runner.exe'" | Select-Object ProcessId, ExecutablePath`.
   Keine fremden Runner pauschal beenden; entscheidend ist der im Fehler genannte Pfad.
3. `cargo build --locked --workspace` erneut ausführen und anschließend die neu
   gebaute GUI starten. Erst deren neu gestartete Runner verwenden die Laufzeitkopien.

Ein direkt gestartetes `target\debug\factory-runner.exe` (auch über `cargo run`)
verwendet diesen GUI-Startweg nicht und muss vor seinem Neubau beendet werden.
`cargo clean` oder das Löschen von Workspaces ist hierfür nicht nötig.

### Speicherbedarf von Rust-Builds

Entwicklungs-, Test- und Release-Builds werden ohne Debugsymbole gebaut
(`debug = 0`, `strip = "debuginfo"`); inkrementelles Kompilieren bleibt lokal aktiv.
Verwaltete Runner geben ihren OpenCode-Unterprozessen für Cargo die Profile
`DEV` und `TEST` mit `DEBUG=0` und `INCREMENTAL=false` mit. Diese Vorgaben gelten
nach Neubau und Neustart des Runners auch für seine Agenten-Builds.
Auch reguläre Release-Builds übernehmen diese Vorgabe aus dem Projektprofil.

Vorhandene Builddateien werden durch die Profiländerung nicht gelöscht.
`cargo clean` entfernt sie, aber auch die gebauten Programme; daher nur ohne
laufende Builds und mit anschließendem Neubau verwenden. Workspaces und
unveröffentlichte Änderungen niemals zum Aufräumen löschen.
Entwicklungs-/Testskripte ermitteln den Buildordner über `cargo metadata`;
`CARGO_TARGET_DIR` und Cargos `build.target-dir` werden dadurch berücksichtigt.
GUI, Server und Runner müssen gemeinsam gebaut werden: Die GUI startet ihre
Hilfsprogramme neben ihrer eigenen Programmdatei, unabhängig vom Buildordner.
Verwaltete Runner reichen ein geerbtes `CARGO_TARGET_DIR` an ihre isolierte
Laufzeit weiter. Bei einer isolierten Laufzeit genügt eine persönliche
`~/.cargo/config.toml` allein nicht, da sie ein separates `HOME` hat.
Ein gemeinsamer Ordner spart wiederverwendbare Abhängigkeiten, ist aber nicht
größenbegrenzt. Gleichnamige Programme verschiedener Worktrees teilen sich dort
den Ausgabepfad; vor dem Start immer den gewünschten Stand bauen.
Bei einem gemeinsamen Ordner betrifft ein unbeschränktes `cargo clean` auch
Builddateien anderer Projekte. Nicht während fremder Builds bereinigen.

Verwaltete Runner warten ihre eigenen Rust-Build-Caches automatisch im Hintergrund,
beim Start und danach alle fünf Minuten, auch ohne Factory-Verbindung:

- Pro Arbeitsverzeichnis bleibt ein stabiler Buildpfad erhalten. Lockfile- oder
  Toolchain-Wechsel erzeugen keine zusätzlichen Cache-Generationen.
- Das Budget beträgt **40 GiB**. Bei weniger als **30 GiB freiem Speicher** werden
  ebenfalls die ältesten ruhenden Builds entfernt. Nach einer Shell-Nutzung gilt
  eine Ruhefrist von 15 Minuten; nach sieben Tagen werden unbenutzte Builds auch
  ohne Speicherdruck entfernt. Caches entfernter Arbeitsverzeichnisse werden beim
  nächsten Wartungslauf geleert. Historische Cache-Generationen sind eingeschlossen.
- Aktive Runner-Aufträge und Cargos native Build-Sperren schützen laufende Builds.
  Gesperrte Caches werden ohne Warten übersprungen und später erneut geprüft.
  Arbeitsdateien, Git-Daten und fremde Buildpfade werden nicht bereinigt.
- Ein installiertes `sccache` wird automatisch als Compiler-Cache verwendet, mit
  eigenem Runner-Verzeichnis, eigenem Server-Endpunkt und **20 GiB Limit**.
  Ohne Installation wird normal kompiliert; ein ausdrücklich gesetzter
  `RUSTC_WRAPPER` bleibt erhalten. Es werden keine Werkzeuge automatisch installiert.

Die Budgets betreffen wiederverwendbare Rust-Builddateien, nicht Quellcode,
Archive, Cargo-Downloads oder andere Werkzeug-Caches. Aktive Builds und frisch
benutzte Ausgaben können das Build-Budget vorübergehend überschreiten; sie werden
nicht mitten in der Arbeit gelöscht. Die Funktion wird mit dem aktualisierten
Runner aktiv, ohne zusätzliche Befehle oder Einstellungen in Desktop oder Android.

Verwaltete Intent-Shells erhalten ein eigenes temporäres Verzeichnis über
`TEMP`, `TMP` und `TMPDIR`. Der Runner entfernt es nach Freigabe der Arbeitskopie
durch die Factory. Eine Archivierung ist dafür nicht erforderlich. Im früheren
gemeinsamen Temp-Ordner werden nur markierte, ruhende Cargo-Builds bereinigt.

Beim Entfernen einer Intent-Arbeitskopie prüft der Runner geänderte LFS-Dateien
durch Wiederherstellung aus dem Ergebnis und Vergleich der Dateiinhalte.
Bei Projekten mit der Regel `/.moebel/` in der obersten `.gitignore` verwirft
er ignorierte Ausgaben in `.moebel/` und `sources/*/build/`. Die Wartung
bereinigt diese Ausgaben auch in zuordenbaren alten `.retained`-Ordnern.
Andere private Dateien und bearbeitete Anhänge bleiben geschützt.

Dark Theme, Aufgaben-/Fragenverwaltung, schreibgeschützte OpenCode-Tabs,
Instanzpräsenz, Orchestrator, Runner, Diagnose und globale Benachrichtigungen.

**Reviewer:** Der Overview zeigt Eingang → Verteilung → Ausführung → Validierung
→ Ergebnis. Der Reviewer vergleicht den Intent und die Antworttexte des Implementers,
ohne Dateien, Code oder tatsächliche Testergebnisse zu prüfen. Konkrete Restarbeit
kommt mit Vorrang zurück in dieselbe Session. Erst eine Freigabe macht den Intent
zum Ergebnis. Offene und archivierte Reviewer-Läufe stehen im linken Menü; das
Reviewer-Model lässt sich in den Factory- und Projekt-Settings wählen.
Ohne Zugang öffnet sich ein Verbindungsdialog mit lokalem Startassistenten.
[Bedienung und Grenzen](docs/gui.md) · [Funktionszuordnung](docs/gui-parity.md).

GitHub CI baut GUI und Runner für Linux/macOS (x86-64 und ARM64) und Windows
(x86-64), dazu Server-Pakete für Linux. Versionstags veröffentlichen nur vollständige
Paketsets mit Prüfsummen. [CI und Releases](docs/ci.md).

### Screenshots

![Factory-Übersicht mit Aufgabenfluss von Eingang bis Ergebnis](screenshot1.jpg)

![Aufgabenarchiv mit Status, Tokenverbrauch und OpenCode-Zugriff](screenshot2.jpg)

## Ausprobieren

Version 0.1.0 ist eine frühe nutzbare Grundlage, nicht der Abschluss aller
15 Arbeitspakete. Gerätezugang, SSE, Docker und Backup/Restore sind implementiert.
Supervisor samt autonomer Compaction/Sessionbeendigung, automatische Wissensextraktion,
Checkpoint-Transfer und Android folgen. Aktueller
[Umsetzungsstand](docs/implementation-status.md).

Die Factory persistiert Projekte, Tickets und Events in PostgreSQL 16+.
Runner behalten ihre lokalen SQLite-Journale. Mit `DATABASE_URL` nutzt die Factory
die konfigurierte Datenbank; ohne diese Variable startet sie das im Binary
mitgelieferte PostgreSQL lokal:
[Build, Startanleitung und Tests](docs/development.md).

```sh
cargo build --workspace --locked
python3 -u scripts/smoke-foundation.py
```

## Codezeilen-Histogramme

[`scripts/loc-histogram.py`](scripts/loc-histogram.py) zeigt pro Sprache die
Verteilung der Codezeilen je Datei. Kommentare und Leerzeilen zählen nicht mit;
die Kategorien trennen Dateien bis 800 LOC von größeren Dateien.
Ein installiertes `cloc` wird verwendet (Debian/Ubuntu: `sudo apt install cloc`).
Fehlt es, lädt das Skript die offizielle Version 2.08 mit SHA-256-Prüfung in
den Benutzer-Cache (`~/.cache/yoloforge/tools/cloc`, respektive unter
`XDG_CACHE_HOME` oder Windows `%LOCALAPPDATA%`). Der erste Aufruf benötigt
dann Zugriff auf GitHub; weitere Aufrufe verwenden den verifizierten Cache.
Windows verwendet die eigenständige EXE, Linux/macOS benötigen Perl.

```sh
python3 scripts/loc-histogram.py
python3 scripts/loc-histogram.py --languages Rust Kotlin Python
python3 scripts/loc-histogram.py --all-languages
python3 scripts/loc-histogram.py --languages Rust --check-limit
```

Standardmäßig werden Rust, Kotlin, Python, Java und JavaScript ausgewertet.
Build-/Cache-Verzeichnisse sind ausgeschlossen; Vendor-Code und identische
Dateien sind enthalten. Alternativ lässt sich `--cloc /pfad/zu/cloc.pl` angeben.
Der gemeinsame Source-Preflight prüft die 800-Codezeilen-Grenze für sämtliche
Rust-Dateien einschließlich Tests und Vendor-Code. Überschreitungen nennen
Dateipfad und Codezeilenzahl und lassen den Preflight fehlschlagen.
Dieselbe automatische Bereitstellung gilt für den lokalen und Factory-Preflight.
Mit `--cloc` angegebene Programme werden unverändert verwendet; Download-,
Prüfsummen- und Ausführungsfehler lassen die Prüfung fehlschlagen.

## Architektur und Planung

Die ausgelagerten Agent-Prompts liegen unter [`prompts/`](prompts/README.md) und
werden beim Build fest in die jeweiligen Binaries eingebettet.

![Geplante Architektur](docs/architecture.svg)

[SVG](docs/architecture.svg) · [PNG](docs/architecture.png) ·
[Editierbare LAML-Quelle](docs/architecture.laml)

Blau: MVP-Prozesse · Grün: persistente Daten · Orange: spätere Erweiterungen.
Runner und OpenCode sind zur Übersicht je Ausführungsort zusammengefasst,
bleiben aber getrennte Prozesse. Pro Stream schreibt nur ein Runner.

- [Architektur und MVP](docs/architecture.md)
- [Datenmodell und Runner-Protokoll](docs/protocol.md)
- [Zugang, Verbindungen und Deployment](docs/access-and-deployment.md)
- [Claude Agent mit dem eigenen Claude-Abo einrichten](docs/managed-opencode.md#claude-agent-einrichten)
- [Umsetzungstickets und Abnahme](docs/backlog.md)
- [Umsetzungsplan für die native Rust-/egui-GUI](docs/gui-plan.md)
- [Repository klonen, registrieren und aktualisieren](docs/repositories.md)
- [Projektgedächtnis und begrenzte Kontextauswahl](docs/knowledge.md)
- [Nachrichtenarchiv und Export](docs/session-archive.md)
- [Geräteschlüssel und Rollen](docs/deployment.md#zugangsschlüssel-und-rollen)
- [Autonomer Session-Supervisor](docs/supervisor.md)
- [Server-Erstabnahme rs9tm](docs/server-acceptance.md)

Status: Rust-Verbindungsdurchstich (F-101), persistente Projekt-/Ticketverwaltung
(F-102), Streams mit persistenter Auftragswarteschlange und verifizierter
[OpenCode-Spike](spikes/opencode/README.md). Runner journalisieren Aufträge und
Ergebnisse lokal, legen isolierte Git-Worktrees an und führen dort OpenCode-Agenten
mit Projektprofilen aus (F-105 / Teil F-106). Zwei parallele schreibende Agenten
und Wiederanlauf während aktiver Tools sind im Labor geprüft. Agentenfragen und
Permissions können über die CLI oder in der Desktop-Oberfläche beantwortet werden.
Persistente Pausewünsche sind vorhanden; bestätigte Pause laufender Prozesse folgt.
