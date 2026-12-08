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

Die Windows-Matrix prüft den eingebetteten PostgreSQL-Lebenszyklus vorab.
Der produktive Start läuft über `pg_ctl`: PostgreSQL lehnt unter Windows
einen direkten Start mit Administratorrechten ab; `pg_ctl` erzeugt dafür
einen eingeschränkten Token. Die Regression prüft Start und Neustart aus
einem Pfad mit Leerzeichen, Datenerhalt, die Sperre gegen einen zweiten
Besitzer sowie Diagnose und Wiederanlauf nach einem Startfehler.
Fehler enthalten einen begrenzten Log-Auszug, bevor temporäre Testordner
gelöscht werden. Die komplette Testsuite nutzt `--no-fail-fast`, damit
Fehler in weiteren Test-Binaries im selben Lauf sichtbar werden.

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

Vor jedem Push läuft derselbe Vorabcheck wie in CI:

```sh
python3 scripts/preflight.py
```

Er prüft generierte Quellen, kompiliert alle Rust-Targets und führt die
Unit-Tests einschließlich der vollständigen Headless-GUI-Suite, der
Runner-Journaltests und der Android-Unit-Tests samt Build und Lint aus.
Er startet keinen PostgreSQL-Server und keine Factory-Dienste. Runner-Journale
nutzen temporäre SQLite-Dateien; PostgreSQL-Integrationstests und die
eingebetteten PostgreSQL-Lebenszyklustests bleiben im vollständigen CI-Lauf.
Beim Runner sind genau zwei PostgreSQL-Integrationstests ausgeschlossen,
beim Server werden die ausdrücklich zustandslosen `stateless_`-Tests ausgeführt.
Alle Server-Integrationstests werden trotzdem mitkompiliert.
Ein leerer Rust-Testfilter zählt nicht als Erfolg. Fehler werden gesammelt,
damit ein Durchlauf alle betroffenen Prüfgruppen zeigt.

Lokalen Push-Hook einmal pro Clone aktivieren (bestehende eigene Hooks vorher
integrieren, nicht überschreiben):

```sh
git config --local core.hooksPath .githooks
```

Der Hook prüft die tatsächlich ausgehenden Commit-IDs in temporären
Git-Exports. Offene Änderungen im Checkout bleiben erhalten und beeinflussen
das Ergebnis nicht. Tags werden auf ihren Commit aufgelöst, reine
Branch-/Tag-Löschungen benötigen keinen Build. Ohne Push:

```sh
python3 scripts/preflight.py --commit HEAD
```

CI teilt dieselbe Prüfdefinition über `--scope source`, `--scope native`
und `--scope android` auf; lokal laufen standardmäßig alle drei Gruppen.
Der Vorabcheck ist keine Freigabe der anderen Zielplattformen oder der
PostgreSQL-Integration. Factory-Pushes mit `--no-verify` umgehen Git-Hooks;
sie benötigen einen zusätzlichen festen Prüfschritt im Integrationsablauf.

Die Factory-Integration nutzt `python3 scripts/preflight.py --integration`:
OpenAPI-Generierung, API-Vertragstests und generierte Statusdateien werden
ohne Rust- oder Android-Build geprüft. Das gemeinsame Zeitlimit für diese
Prüfungen ist 30 Sekunden; ein Timeout lässt die Integration nicht passieren.
Der lokale Release-Check `scripts/release-check.py` führt weiterhin den
vollständigen Vorabcheck und optimierte native Builds vor dem Tagging aus.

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
