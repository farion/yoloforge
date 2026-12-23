# GitHub CI und Releases

Die Workflows folgen dem Aufbau von LAML: native Runner, schreibgeschützte
Build-Jobs und eine getrennte Veröffentlichung des vollständigen Paketsets.
Android-Releases
enthalten ein signiertes App Bundle für Google Play und eine signierte APK
für die direkte Installation.

| Plattform | Architektur | GUI | Runner | Separates Server-Paket |
| --- | --- | --- | --- | --- |
| Linux / Ubuntu 24.04 | x86_64, aarch64 | ja | ja | ja |
| macOS | Apple Silicon aarch64 | ja | ja | nein |
| Windows / MSVC | x86_64 | ja | ja | nein |

Insgesamt entstehen zehn Archive mit einzelnen `.sha256`-Dateien. macOS-GUIs
enthalten eine `.app`, Windows verwendet ZIP, Unix-Pakete verwenden `.tar.gz`.
GUI-Pakete enthalten auf jeder Plattform den passenden Runner, `factoryd`
und die verifizierte OpenCode-Laufzeit.
Kein Paket enthält Laufzeitdaten, Tokens oder Journale.

## Workflows

- `.github/workflows/ci.yml`: Push auf `main`, Pull Requests und manueller Start.
  Der Android-Job baut und prüft die Debug-APK mit Gradle und stellt sie
  sieben Tage als Actions-Artefakt `yoloforge-android-development` bereit.
- `.github/workflows/build.yml`: gemeinsame native Build-Matrix für CI und Releases;
  Tests für Plattformcode, Protokoll, Runner, GUI und Server.
  GUI-Tests sind zustandslose egui-Tests ohne Benutzerfenster.
  Die gepinnte OpenCode-Laufzeit wird heruntergeladen, per SHA-512 geprüft
  und vor dem Paketieren mit `--version` geprüft. Anschließend werden die fertigen Archive in ein
  temporäres Verzeichnis entpackt und alle enthaltenen Binaries mit `--version`
  außerhalb des Build-Verzeichnisses geprüft, ohne Dienste oder GUI-Fenster.
  Pakete stehen als `packages-OS-ARCH` sieben Tage
  als Actions-Artefakte bereit.
  Pull Requests testen alle Plattformen, bauen und prüfen die Pakete aber nur
  für Linux x86_64. Paketfehler der anderen Plattformen zeigt erst `main` oder
  vorab ein manueller Start mit dem PR-Commit als `ref`.
- `.github/workflows/release.yml`: Tag-Push `v*` oder manueller Start mit einem
  vorhandenen Tag. Tag und Workspace-Version müssen übereinstimmen. Der
  Release-Workflow führt die native Build- und Testmatrix selbst aus; ein
  vorheriger `CI`-Lauf auf `main` ist keine Voraussetzung. Alle Release-Builds
  müssen erfolgreich sein, die zehn nativen Pakete, beide Android-Dateien und ihre SHA-256-Prüfsummen müssen
  vorliegen. Erst dann wird das Draft-Release veröffentlicht.

Bei Plattformfehlern zuerst den betroffenen Commit nativ prüfen, **bevor**
ein neuer Release-Tag gesetzt wird. Für Windows:

```sh
gh workflow run build.yml --ref <branch> -f ref=<commit> -f windows_only=true
gh run list --workflow build.yml --branch <branch>
gh run watch <run-id> --exit-status
```

`--ref` wählt die Workflow-Version; `ref` pinnt den zu prüfenden Quellstand.
Der Windows-Lauf muss inklusive Release-Kompilierung, Entpackprüfung und
Artefakt-Upload grün sein. Erfolgreiche Linux-Tests, ein grüner Einzeltest
oder der bloße Start eines Workflows sind kein Windows-Buildnachweis.
Das Artefakt `packages-windows-x86_64` kann schon vor dem Release zum Testen
heruntergeladen werden. Keine Tests überspringen, um ein Paket zu erzeugen.

Lokal und in der nativen GitHub-Matrix laufen dieselben datenbankfreien
Tests ausschließlich über `scripts/preflight.py --scope native`.
Es gibt keinen zweiten Testplan und keinen PostgreSQL-Lebenszyklustest in CI.
Windows-Pfadnormalisierung und Fehlerdiagnosen werden ohne Serverstart geprüft.
Der produktive eingebettete PostgreSQL-Server bleibt unverändert Bestandteil
der Pakete. Sein Start läuft unter Windows über `pg_ctl`.

Beispiel bei Workspace-Version `1.2.3`: Nach erfolgreicher nativer Prüfung
genau den geprüften Release-Commit taggen:

```sh
git tag -a v1.2.3 <release-commit> -m "Release v1.2.3"
git push origin v1.2.3
```

Tags mit Vorabkennung, z.B. `v1.2.3-rc.1`, werden als GitHub-Prerelease ohne
`latest` veröffentlicht. Ein fehlgeschlagenes Draft-Release kann erneut befüllt
werden; ein bereits veröffentlichtes Release wird nicht überschrieben.
Der Publish-Job nutzt `GITHUB_TOKEN` mit `contents: write`. Der Android-Build
benötigt die [Signing-Secrets](android.md#stabile-release-signierung).
Es erfolgt kein Deployment auf Betreiber-Server.

## Lokale Checks

Vor dem Push läuft ein schneller Quellcheck mit insgesamt 9 Sekunden
Zeitbudget (einschließlich Commit-Export):

```sh
python3 scripts/preflight.py
```

Er prüft Python-/TOML-Syntax, Rust-Syntax mit `rustfmt` ohne Formatänderungen,
generierte Quellen, API-Verträge und Cargo-Metadaten offline.
Er startet weder Compiler noch Gradle, Downloads, PostgreSQL oder Factory-Dienste.
Ein Timeout stoppt auch die Kindprozesse und blockiert den Push. Benötigt werden
Python 3.11+ und die Rust-Tools einschließlich `rustfmt`.
Typfehler, Linking und plattformspezifische Fehler prüft GitHub; ein vollständiger
Rust-/Android-Build lässt sich nicht zuverlässig in zehn Sekunden prüfen.

Die ausführlichen CI-Partitionen kompilieren alle Rust-Targets und führen die
datenbankfreien Unit-Tests einschließlich Headless-GUI, Runner und Android samt
Build und Lint aus. Runner-Journale
nutzen temporäre SQLite-Dateien. PostgreSQL-Integrationstests und eingebettete
PostgreSQL-Lebenszyklustests laufen weder lokal noch in CI.
Beim Runner sind zwei alte PostgreSQL-Integrationsfixtures ausgeschlossen;
beim Server laufen die datenbankfreien `stateless_`-Tests.
Scheduler-Entscheidungen für Offline-Neustarts, Befehlszustände,
Ownership-Fencing, Runtime-Bindungen und lokale Repository-Quellen werden
direkt an den produktiv verwendeten Entscheidungsfunktionen getestet.
Boot-Wechsel benötigen dieselbe Maschine und eine neue Boot-ID.
Alte Server-Integrationsfixtures werden weiterhin kompiliert, sind aber
keine ausgeführten Logiktests. Die datenbankfreie Suite prüft weder SQL-Ausführung
noch Migrationen oder Transaktionsisolation.
Ein leerer Rust-Testfilter zählt nicht als Erfolg. Fehler werden gesammelt,
damit ein Durchlauf alle betroffenen Prüfgruppen zeigt.

Lokalen Push-Hook einmal pro Clone aktivieren (bestehende eigene Hooks vorher
integrieren, nicht überschreiben):

```sh
git config --local core.hooksPath .githooks
```

Der Hook prüft die tatsächlich ausgehenden Commit-IDs in temporären
Git-Exports. Offene Änderungen im Checkout bleiben erhalten und beeinflussen
das Ergebnis nicht. Release-Tags müssen zur Cargo-Version passen.
Tags werden auf ihren Commit aufgelöst, reine
Branch-/Tag-Löschungen benötigen keinen Build. Ohne Push:

```sh
python3 scripts/preflight.py --commit HEAD
```

CI teilt dieselbe Prüfdefinition über `--scope source`, `--scope native`
und `--scope android` auf; diese ausführlichen Gruppen laufen lokal nur auf
ausdrücklichen Aufruf, nicht im Push-Hook.
Der Vorabcheck ist keine Freigabe der anderen Zielplattformen oder der
Release-Pakete. Factory-Pushes mit `--no-verify` umgehen Git-Hooks;
sie benötigen einen zusätzlichen festen Prüfschritt im Integrationsablauf.

Die Factory-Integration nutzt `bash .factory/validate.sh` für den isolierten
Kandidaten. Parallel zu OpenAPI-Generierung, API-Vertragstests und generierten
Statusdateien werden Python-/TOML-Syntax, Factory-JSON und Workspace-Versionen
gegen Cargo.lock geprüft. Die Prüfung kompiliert nicht, benötigt keine
Dependency-Caches und startet keine Downloads.
Der Watchdog stoppt den gesamten Prozessbaum nach 28 Sekunden innerhalb des
30-Sekunden-Gesamtbudgets. Werkzeug- und Ausführungsfehler beenden die Prüfung
mit Status 2, ein Timeout mit 124.
Der native Preflight behält `cargo check --locked -p factory-core --all-targets`
mit Compilerwarnungen als Fehler sowie alle Workspace-Builds und Tests bei.
Rust-/Android-Builds sind nicht Teil dieses kurzen Integrationschecks.
Der getrennte lokale Release-Check prüft vor dem Tagging den vollständigen
Preflight und optimierte native Builds. Plattform-Builds und Release-Paketprüfungen
laufen zusätzlich auf GitHub.

```sh
cargo test --locked -p factory-platform -p factory-opencode -p factory-runner
cargo test --locked -p factory-gui
python3 scripts/test-package-release.py
actionlint
```

`scripts/package-release.py` erstellt Pakete aus bereits gebauten Binaries.
Für ein lokales GUI-Paket die verifizierte Laufzeit zuerst in dasselbe
Binary-Verzeichnis kopieren:

```sh
CARGO_TARGET_DIR="$PWD/target" cargo build --locked --release -p factory-gui -p factoryd -p factory-runner
cargo run --locked -p factory-opencode --example package_distribution -- "$PWD/target/release"
```

`scripts/verify-release.py` weist fehlende, zusätzliche oder beschädigte Pakete
zurück und schreibt `SHA256SUMS`.
Herstellersignaturen und macOS-Notarisierung sind noch nicht eingerichtet.
Container-Containment bleibt Linux-only; siehe [Runner-Installation](runner-installation.md).
