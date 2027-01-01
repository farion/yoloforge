# Factory- und Projekt-Einstellungen auf Android

## Funktionsgegenüberstellung

Desktop-Referenzen liegen in `crates/factory-gui/src/`: `project_settings.rs`,
`model_settings.rs`, `skill_settings.rs`, `mcp_settings.rs` und
`values_settings.rs`. Android verwendet dieselben Factory-Endpunkte, keine
separate Android-Settings-API. Die Formulare und Entwurfszustände liegen in
`android/shared/src/commonMain/kotlin/dev/yoloforge/mobile/`.

| Bereich | Desktop | Android / gemeinsame Umsetzung |
| --- | --- | --- |
| Einstieg | Globale Factory-Settings und Projekt-Settings | Factory-Menü und Projektmenü; App-Einstellungen bleiben separat |
| Provider | Anbieter, Zugangsdaten, Modelle, Verbindung und Nutzung | `ProviderAdministration`: dieselben Anbieter, maskierte Schlüssel, explizite Verbindungs-/Nutzungsabfrage und Google-Cloud-Kontingentkonfiguration |
| Provider-OAuth | Browseranmeldung, Code-/automatischer Abschluss, Abbruch | Browserübergabe, automatischer Abschluss und manuelle Codes; Completion-Receipt verhindert doppelte Abschlüsse nach Transportfehlern |
| Claude Agent | Anmeldung auf zugeordnetem Runner | Bestehender Claude-Agent-Endpunkt; Runnerwahl wird ausdrücklich geladen, nicht beim Öffnen aller Settings |
| Default-Modelle | Factory-Default, Rollen, Reasoning und Projektvererbung | `ModelAdministrationScreen`: Factory-/Projektformular mit sechs Rollen, Katalogauswahl, Reasoning und effektivem Modell |
| Factory-Skills | Import und neue Version eines bestehenden Skills | `SkillAdministration`: Android-Datei-/Verzeichnisdialog; UTF-8, relative Pfade, Mengen-/Größenlimits und sichere YAML-Metadatenprüfung |
| Projekt-Skills | Factory-Freigaben und Repository-Skills | `ProjectSkillSettings`: bestehende Freigaben und IDs aus `.opencode/skills` |
| Factory-MCPs | Lokale und Remote-MCPs, Authentifizierung, Tests | `McpAdministration`: Runnerzuordnung, Programm/Argumente, Header-/Bearer- und OAuth-Konfiguration, explizite Tests und Discovery |
| MCP-OAuth | Browser und Loopback-Callback | Bestehender Callback `http://127.0.0.1:52818/mcp-oauth/callback`; NanoHTTPD als Android-Listener |
| Projekt-MCPs | Factory-Freigaben, maximal acht | `ProjectMcpSettings`: historische `required`-Einträge bleiben lesbar; bearbeitete Freigaben sind optional und blockieren keine Aufträge |
| Werte und Secrets | Factory-/Projektwerte, Beschreibungen und Freigaben | `ValueAdministration` und vorhandenes `ProjectValueEditorScreen`; Factory-Projektfreigaben zusätzlich zu Agent-/Workflowfreigaben |
| Geräte und Zugänge | Aktive Zugänge, Anlegen, bestätigter Widerruf | `DeviceSettings`: Name und Rolle, neuer Schlüssel maskiert mit expliziter Anzeige; Widerruf direkt am Eintrag mit Bestätigung |
| Lokale Sprache | Auto, English, Deutsch pro Gerät | Dasselbe gemeinsame Sprachformular in Factory- und App-Einstellungen, auch ohne Verbindung; beide Sprachen im App Bundle verfügbar |
| Projektinformationen | Name, Kürzel, Repository, Basisbranch, Logfreigabe | Vorhandenes `ProjectEditorScreen` mit bestehender Validierung und normalisiertem PATCH nur geänderter Felder |
| Limits | Sessions und Token-Budgets | `SessionLimitSettings` und `TokenBudgetSettings`, unbegrenzte oder numerische Budgets je Bereich |
| Supervisor | Aktivierung, Auswertungsbudget, Intervall | `SupervisorSettings`; ohne vorhandene Policy derselbe Hinweis wie auf Desktop, keine erfundene Erstellungs-API |

## Navigation, Speichern und Sicherheit

- Dokumente und Untereditoren sind nach Verbindung, Projekt und Bereich getrennt.
  Navigation und Activity-Neuerstellung erhalten Entwürfe im ViewModel.
- Verbindungs-/Credential-Wechsel entfernt die zugehörigen Dokumente,
  Secret-Eingaben und ausstehenden Navigationsaktionen. Secret-Eingaben werden
  weder im Activity-Bundle noch in einer dauerhaften Schreibwarteschlange abgelegt.
- Verlassen und Verwerfen sind unterschiedliche Aktionen: Zurück/Schließen
  verwirft Änderungen nicht stillschweigend; explizites Verwerfen ist bestätigt.
- Speichern wartet auf die Factory-Antwort. Identische Wiederholungen behalten
  die Request-ID; Eingaben während eines Saves bleiben erhalten.
- Revisionskonflikte benötigen die Entscheidung, den Factory-Stand zu übernehmen
  oder eigene geänderte Felder auf diesen Stand anzuwenden.
- Öffnen lädt Einstellungsdokumente und notwendige Auswahlkataloge, aber startet
  keine Provider-, Runner- oder MCP-Verbindungstests. Generische
  Snapshot-Aktualisierungen laden diese Dokumente nicht erneut.
- Invalidierungen während laufender Reads/Writes gehen nicht verloren.
  Mutationsabschlüsse aktualisieren das ursprüngliche Dokument, nicht eine
  inzwischen geöffnete andere Seite.
- Untereditoren halten die Speichern-Aktionen außerhalb des scrollenden Inhalts.
  Anwendungsbeschriftungen verwenden gemeinsame deutsche/englische Ressourcen;
  Namen, Eingaben, Serverantworten und Protokollwerte bleiben unverändert.

## Verhaltenstests

Unter `android/shared/src/commonTest/kotlin/dev/yoloforge/mobile/`:

- `SettingsDocumentTest`: Cache, Konflikte, Retry-ID, Eingaben während Save und
  nachgelagerte Aktualisierung.
- `SettingsEntryEditorTest`: Untereditoren, Initialisierung, Konflikte und Retry.
- `SettingsRequestsTest`: vorhandene API-Verträge und validierte Schreibdaten.
- `FactoryModelSettingsTest`: Modell-/Reasoningkatalog und Rollen.
- `SkillImportTest`: Pfade und Importlimits.

Unter `android/app/src/test/kotlin/dev/yoloforge/mobile/`:

- `AdministrationViewModelTest`: Verbindung/Projekt, Cache, Konflikte,
  Katalogantworten und Refresh-Rennen.
- `AdministrationMcpWritesTest`: HTTP-Revisionskonflikte und Berechtigungsfehler.
- `AdministrationLifecycleTest`: echte Activity-Neuerstellung, flüchtiger
  Secret-Entwurf, Offline-Sprachroute und gerätelokale Sprachkonfiguration.
- `AdministrationComposeTest`: Maskierung, feste Speichern-Fußzeile,
  Konfliktentscheidung, lokale Sprachwahl und Übersetzung ohne Änderung von Namen.
- `SkillImportRepositoryTest`: Storage-Access-Framework-Dokumente und Verzeichnisse,
  sichere YAML-Auswertung, UTF-8 und Dateilimits.
- Vorhandene `ProjectValueMutationTest`, `ProjectValueJsonTest`,
  `ProjectConfigurationAdapterTest` und `NavigationSnapshotTest` sichern die
  wiederverwendeten Werte-, Projekt- und Navigationsverträge ab.

Die Android-Ansicht nutzt Material-/Compose-Listen und System-Dateidialoge statt
Desktop-Fenster, Hover-Aktionen oder Drag-and-drop. iOS ist noch nicht implementiert;
gemeinsame Geschäftslogik und adaptive Formulare bleiben in Compose Multiplatform.

## Prüfergebnis dieses Arbeitsstands

- 67 Tests in 15 Suites: keine Fehler, keine übersprungenen Tests.
- `:shared:lint`, `:app:lintDebug` und
  `:app:compileDebugAndroidTestKotlin` erfolgreich.
- `:app:assembleDebug` erfolgreich; keine Compiler-Warnungen in diesen Läufen.
- `bash scripts/format.sh --check` erfolgreich mit Rustfmt, Ruff 0.14.10 und
  ktfmt 0.58. Die Linux-Ausführung verwendet ein JDK, nicht nur eine JRE.
- `python3 scripts/preflight.py --scope source` erfolgreich, einschließlich
  API-/Storage-Generierungsprüfung, Architekturgrenzen und Größenprüfungen.
  Der unpartitionierte Quick-Preflight überschreitet auf diesem Windows-/WSL-
  Checkout seine Neun-Sekunden-Grenze; die vollständige Source-Partition besteht.
- Buildausgaben, SDK, Gradle-Cache und Prüfprotokolle liegen außerhalb des
  Checkouts. Vorhandene ältere Kotlin-Fehlerlogs bleiben unverändert.

Die Testläufe verwenden Robolectric/Compose und HTTP-Fixtures, keine
Testdatenbank, Factory-Dienste oder Benutzer-GUIs. Die Instrumentation-Tests
wurden kompiliert; ein Emulator-/Gerätelauf ist nicht Bestandteil dieser Prüfung.

Reproduzierbare Settings-Prüfung mit vorhandener Android-Toolchain:

```sh
./android/gradlew -p android \
  :shared:testAndroidHostTest \
  --tests 'dev.yoloforge.mobile.Settings*Test' \
  --tests 'dev.yoloforge.mobile.SkillImportTest' \
  --tests 'dev.yoloforge.mobile.FactoryModelSettingsTest' \
  :app:testDebugUnitTest \
  --tests 'dev.yoloforge.mobile.Administration*Test' \
  --tests 'dev.yoloforge.mobile.SkillImportRepositoryTest' \
  --tests 'dev.yoloforge.mobile.ProjectValue*Test' \
  --tests 'dev.yoloforge.mobile.ProjectConfigurationAdapterTest' \
  --tests 'dev.yoloforge.mobile.NavigationSnapshotTest' \
  :shared:lint :app:lintDebug :app:compileDebugAndroidTestKotlin \
  :app:assembleDebug
bash scripts/format.sh --check
python3 scripts/preflight.py --scope source
```

In isolierten Runner-Arbeitsbereichen Buildverzeichnisse und Gradle-Projektcache
über die vorhandene externe Build-Konfiguration außerhalb des Checkouts halten.
