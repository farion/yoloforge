# Factory-verwaltetes OpenCode (Vorschau)

RTK OSS und Caveman gehören zu den verwalteten Runner-/Merger-Umgebungen.
Versionen, automatische Installation und Schutzregeln: [Tokenverbrauch](token-efficiency.md).

## Strukturierter Chat-Handlungsbedarf

Das verwaltete Plugin registriert `factory_turn_signal`. Der Agent liefert vor
seiner abschließenden Antwort `{status: "completed" | "needs_input", reason: "…"}`.
`needs_input` ist der Normalfall: Fortsetzung, Ergebnisprüfung/Abnahme,
Entscheidung über nächste Schritte oder Archivierung, Antworten, Freigaben und
angebotene Aktionen (auch Intent-/Release-Erstellung ohne Fragetool).
Nur `completed` erklärt das gesamte Anliegen ausdrücklich für erledigt, ohne
ausstehende Nutzeraktion. Ein Antwortende oder erfolgreicher Lauf genügt nicht.
Das weiterhin lesbare Legacy-Signal `idle` erklärt keinen Chat für abgeschlossen.
Die bloße Möglichkeit, einen neuen Prompt zu senden, verhindert einen echten
Abschluss nicht. Die Metadaten werden
mit der Quellnachricht in der nativen Session gespeichert, nicht an den
Antworttext angehängt. Originalantworten und Toolverlauf bleiben erhalten.

Für manuell übernommene Turns und Diskussionen validiert der Runner das
Schema und die zeitliche Zugehörigkeit zur aktuellen Eingabe. Fehlende,
ungültige oder veraltete Signale lösen eine idempotente Protokollkorrektur in
derselben Session aus. Es gibt weder Textheuristik noch separaten Klassifizierer.
Während der Korrektur bleibt der Turn aktiv. Native Fehler werden weiterhin
als konkrete Ausführungsfehler behandelt.

Chat-Ausführung und Handlungsbedarf bleiben unabhängig. Die vorhandene
Hintergrundprojektion liest nur relationale Text-/Signalstatus-Fakten und hält
explizite, entscheidungsfreie Abschlüsse im instanzlokalen Cache fest.
Ansichtsrequests lesen diesen Cache, keine Historie und keine externen Systeme.
Beendete Chat-Läufe ohne expliziten Abschluss bleiben lila, auch während der
Archivzustellung; Chats warten dafür nicht auf eine zusätzliche LLM-Korrekturrunde.
Offene Entscheidungen und Aktionsangebote bleiben bis zur nächsten echten
Nutzereingabe erhalten, auch nach einem späteren `completed`.
Desktop und Android zeigen „Bereit“ mit ruhendem lila Chatsymbol, wenn der Agent
geantwortet hat und der Chat für die nächste Nutzereingabe bereit ist. Native
Fragen und Freigaben behalten ihre spezifische Beschriftung. Grün „Fertig“
erscheint nur bei explizitem Abschluss des Auftrags ohne offene Entscheidung.
Neue leere Chats sind neutral.
Im aktuellen Checkout ist kein iOS-/Compose-Multiplatform-Client enthalten.

## Nativer Modellverkehr

Verwaltete ChatGPT-Ausführungen verwenden OpenCodes natives
`@opencode/ai/providers/openai/responses`, nicht den generischen
OpenAI-kompatiblen Provider und nicht den Factory-Modellrelay.
OpenCode sendet direkt an OpenAI; WebSocket-/Responses-Verarbeitung,
Prompt-Cache-Key, Toolformate und Komprimierung bleiben native OpenCode-Logik.
Modelllimits, Varianten und Fähigkeiten kommen aus dem nativen OpenCode-Katalog.

Die zentrale Factory-OpenCode-Instanz bleibt Eigentümerin der Logins.
Sie löst Zugangsdaten über ihre native Integration auf und erneuert OAuth-Tokens.
Autorisierte Runner erhalten über `/v1/model-access/{access}/native` die zum
gebundenen Zugang gehörige Autorisierung und freigegebene native Modellmetadaten.
ChatGPT delegiert nur den kurzlebigen Zugriffstoken und die Account-ID;
rotierende OAuth-Refresh-Tokens werden nicht verteilt. Diese Freigabe setzt
einen vertrauenswürdigen Runner voraus: Modellverkehr geht nicht mehr durch
einen zentralen Proxy, der jede Anfrage einzeln begrenzen könnte.
Antworten sind mit `Cache-Control: no-store` markiert.

Der Factory-Merger bindet seine bisherigen Zugangs-Aliasse über eine private
native OpenCode-RPC. Dabei bleiben Credentials im zentralen OpenCode.
Bestehende Factory-Zugangs-IDs und Session-IDs ändern sich nicht.
Die alten Relays bleiben zur Kompatibilität mit älteren Clients vorhanden;
neue verwaltete Konfigurationen dieser sieben Provider verwenden sie nicht.
Die Factory implementiert keinen eigenen OAuth-Refresh mehr.

| Zugang | Nativer Modellpfad |
|---|---|
| ChatGPT | Nativer OpenAI-Responses-Provider, direkt zu OpenAI |
| Gemini, Anthropic, OpenRouter | Eigene native Protokollpakete und native Katalogmetadaten, direkt zum Anbieter |
| GitHub Copilot | Unverändertes natives Copilot-Plugin für Discovery, Protokollwahl und Request-Header, direkt zu GitHub |
| Ollama | Unverändertes natives Ollama-Plugin für `/api/tags` und `/api/show`, direkter kompatibler Modellverkehr |
| LiteLLM | Nativer kompatibler Provider; native Basismodell-Metadaten plus explizite Deployment-Limits aus `/model/info`, sofern dieser Endpunkt freigegeben ist |
| Claude Agent, OpenCode Free | Bereits native Direktanbindung, unverändert |
| OpenCode Console | Weiterhin Factory-Relay; nicht Bestandteil dieser Umstellung |

Ein schmaler Identitätsadapter führt die nativen Copilot-/Ollama-Plugins pro
Factory-Zugang aus. Er übersetzt Provider-IDs, bindet den richtigen Credential
und beschränkt die Modellauswahl; er implementiert weder Discovery noch Inferenz
ein zweites Mal. Konten werden nicht global umgeschaltet. Ollama-Modelle werden
erst nach nativer Discovery aktiv, damit keine geratenen Toolfähigkeiten oder
Kontextlimits zum Start verwendet werden.

API-Schlüssel und Copilots GitHub-Device-Token sind beim Anbieter nicht automatisch
kurzlebig. Die Factory erneuert die delegierte Freigabe spätestens nach fünf
Minuten; der Runner hält die enthaltenen Geheimnisse nur im Speicher, nicht im
Credential-Store oder in seiner Konfiguration. Ein bereits ausgegebener
API-Schlüssel lässt sich nur beim Anbieter selbst widerrufen. Daher dürfen nur
vertrauenswürdige Runner diesen Zugang erhalten.

Direktverkehr setzt voraus, dass die konfigurierten LiteLLM-/Ollama-Endpunkte vom
ausführenden Host erreichbar sind. `127.0.0.1` bezeichnet dort den jeweiligen
Runner, nicht den Factory-Host. Es gibt keinen stillen Rückfall auf einen Relay.

Für die übrigen Provider wurde kein gleicher Cache-Verlust wie bei ChatGPT
gemessen; die Umstellung erhält deren natives Verhalten, ohne eine bestimmte
Cachequote zu versprechen.

Die zentrale OpenCode-Instanz ist Teil jedes `factoryd`-Starts. Persönliche
Dienste, Einstellungen und Logins werden nicht übernommen. Serverdatenbank
vor einem Upgrade auf Schema 35 sichern.

## Restkontingente im Menü

Desktop und Android zeigen unter **AI Provider** die verbundenen, konfigurierten
Zugänge. Der Balken nutzt die niedrigste verbleibende Prozentzahl der von OpenAI
gemeldeten kontoweiten Codex-Zeitfenster. Modellbezogene Zusatzlimits, Abo,
Reset-Zeiten und Aktualisierungszeit stehen im Tooltip; unter Android öffnet
Antippen dieselben Details. Fehlende, abgelaufene oder offline nicht abrufbare
Werte erscheinen grau, nicht als 0 %. Andere Provider ohne Kontingentmeldung
bleiben ebenfalls grau.

`GET /v1/models/usage` liefert ausschließlich Anzeigeinformationen, keine
Credentials. Die Factory fragt OpenAIs `/backend-api/wham/usage` lesend mit dem
gebundenen Login ab und hält das Ergebnis maximal 30 Sekunden bis zum nächsten
Refresh im Arbeitsspeicher. Gleichzeitige Clients teilen sich diese Abfragen;
langsame Anbieter werden im Hintergrund aktualisiert. Es entstehen keine
Modellaufrufe; die Messwerte werden nicht dauerhaft gespeichert.

### Gemini: optionale Google-Cloud-Anbindung

Unter **Factory-Settings → Modell-Anbieter → Vorhandene Zugänge** am
Gemini-Zugang auf das Kontingent-Symbol klicken und **Cloud-Kontingentanzeige
aktivieren** auswählen. Das ist auch für bereits verbundene Gemini-Zugänge
möglich; der vorhandene API-Schlüssel bleibt unverändert.

1. Die **Google-Cloud-Projekt-ID** eintragen, zu der der Gemini-API-Schlüssel gehört.
2. Über **Cloud Monitoring API aktivieren** die Monitoring API für dieses Projekt
   einschalten.
3. Über **Service Account und JSON-Schlüssel erstellen** die
   [Service-Account-Verwaltung](https://console.cloud.google.com/iam-admin/serviceaccounts)
   öffnen, einen eigenen Service Account anlegen und ihm im Zielprojekt
   ausschließlich die Rolle **Monitoring Viewer** (`roles/monitoring.viewer`) geben.
4. Am Service Account unter **Schlüssel → Schlüssel hinzufügen → Neuen Schlüssel
   erstellen → JSON** einen Schlüssel erzeugen. Die JSON-Datei vollständig in
   **Service-Account-Schlüssel (JSON)** einfügen und speichern.
   Die Oberfläche verlinkt außerdem
   [Googles Schlüssel-Anleitung](https://cloud.google.com/iam/docs/creating-managing-service-account-keys).
   Falls eine Organisationsrichtlinie Schlüssel verhindert, muss deren Administrator
   eine passende Freigabe erteilen; YoloForge umgeht diese Richtlinie nicht.

Die Factory speichert den privaten Schlüssel verschlüsselt im bestehenden
Secret-Vault. Er erscheint weder in Leseantworten noch in Desktop-Einstellungen
oder auf Runnern. Beim erneuten Speichern behält ein leeres Schlüsselfeld den
gespeicherten Schlüssel; ein neues JSON ersetzt ihn. Deaktivieren oder Löschen
des Gemini-Zugangs entfernt diese Zusatzkonfiguration. Ein bei Google erstellter
Schlüssel muss bei Bedarf zusätzlich dort widerrufen werden.

Die Factory liest die veröffentlichten Gemini-Quota-Metriken aus Cloud Monitoring
einmal pro Minute im Hintergrund; Desktop und Android verwenden denselben Cache.
Anfragen und Eingabetokens werden pro gemeldetem Modell/Limit getrennt. Der Balken
zeigt den kleinsten Restprozentsatz der verfügbaren Messwerte, kein gemeinsames
Guthaben. Tagesverbräuche summieren Googles gemeldete Deltas seit Mitternacht
`America/Los_Angeles`, Minutenlimits verwenden den jüngsten vollständigen
Minuten-Messwert. **Die Daten sind verzögert, keine Live-Freigabe für weitere
Anfragen.** Fehlen passende Messwerte, wird kein Verbrauch von null angenommen.
Die Details nennen fehlende Einrichtung, fehlenden Zugriff oder ausbleibende
Messwerte. Nicht veröffentlichte Limits lassen sich nicht anzeigen; die
[AI-Studio-Kontingentansicht](https://aistudio.google.com/rate-limit) bleibt dafür
maßgeblich.

Die Zusatzabfragen erzeugen keine Gemini-Modellkosten. Cloud-Monitoring-Lesezugriffe
können aber nach Ausschöpfen des kontoweit geteilten Freikontingents Kosten
verursachen; die Oberfläche verlinkt die
[aktuelle Google-Preisliste](https://cloud.google.com/products/observability/pricing).
Google kann bereits für `timeSeries.list` ein aktiviertes Abrechnungskonto im
Zielprojekt verlangen, auch wenn Anmeldung und Metrikdefinitionen lesbar sind.
Das Freikontingent für Monitoring-Abfragen ersetzt diese Voraussetzung nicht.
Abrechnung nicht allein für diese Anzeige aktivieren, ohne die Folgen für
Gemini-Aufrufe zu prüfen: Ein verknüpftes Abrechnungskonto kann auch diese
kostenpflichtig machen. YoloForge aktiviert keine Abrechnung und nennt diese
Voraussetzung als eigenen Fehler. Ohne Abrechnung bleibt die
[Kontingentansicht in AI Studio](https://aistudio.google.com/rate-limit) verfügbar.
Ohne Zusatzkonfiguration werden keine Google-Cloud-Abfragen ausgelöst, und Gemini
bleibt unabhängig von Monitoring-Verfügbarkeit und -Berechtigungen nutzbar.

## Betrieb

`factoryd` startet und beaufsichtigt ein eigenes **OpenCode 2.4.1**, bindet
es an Loopback und hält dessen Zustand in einem privaten Verzeichnis neben
der Factory-Datenbank (`factory.sqlite3.opencode/`). Im Container wird das
Binary beim Image-Build installiert. Beim direkten Start lädt `factoryd` es bei
Bedarf in dieses private Verzeichnis, prüft die fest hinterlegte SHA-512-Summe
und verwendet es bei weiteren Starts wieder. Ein absoluter Pfad in
`FACTORY_OPENCODE_BIN` hat Vorrang; persönliche Installationen aus dem `PATH`
werden nicht übernommen. Es gibt keinen Gateway-Schalter.

Das zentrale OpenCode liest seine Konfiguration ausschließlich aus
`factory.sqlite3.opencode/config/opencode/`. Automatische Projektkonfiguration
und Claude-Code-Konfigurationsübernahme sind dort abgeschaltet; geerbte
OpenCode-Umgebungsvariablen werden ebenfalls nicht übernommen. Persönliche
`.opencode`-Verzeichnisse und `opencode.json(c)` neben oder oberhalb der
Factory-Datenbank werden weder eingelesen noch als Startfehler behandelt.
Beim Runner kommen die freigegebenen Konfigurationen im jeweiligen Repository
hinzu: Die Suche endet an der Wurzel des aktuellen Checkouts/Worktrees. Native
Repo-Agents, Commands, Skills und Konfigurations-Neuladen bleiben erhalten.
Übergeordnete und systemweite OpenCode-Konfiguration (auch `/etc/opencode`)
wird nicht geladen und blockiert den Start nicht. Die bestehenden Prüfungen
für nicht freigegebene Provider, Modelle und Plugins **im Repo** bleiben aktiv.

Die Isolation verwendet den nativen `@opencode/server` und dessen
Konfigurationsloader in derselben gepinnten Version wie das Binary. Nur die
Suchgrenze und Systemkonfigurationssuche werden angepasst; es gibt keinen
zweiten Konfigurationsparser. Das Binary bringt die benötigte Bun-Runtime mit.
Auch diese Runtime erhält feste eigene Bun-/TypeScript-Konfigurationsdateien;
automatisches Laden von `.env` und automatisches Nachinstallieren beim
Serverstart sind deaktiviert. Die Grenze betrifft die Konfigurationserkennung,
nicht die normalen, durch Permissions geregelten Dateizugriffe der Agenten.
Für die Werkzeugerkennung übernimmt der Runner `PATH`, konfigurierte Java-
und Android-SDK-Pfade sowie Windows-Installations- und Compiler-Suchpfade.
Das private Profil und die eigenen OpenCode-Konfigurationsverzeichnisse bleiben
getrennt. Visual Studio muss für direkte MSVC-Aufrufe eine initialisierte
Build-Umgebung bereitstellen; `scripts/test-gui-windows.ps1` richtet diese für
gezielte Rust-Tests selbst ein.
Beim ersten direkten Start werden die zusätzlich benötigten Servermodule über
das eingebettete `bun.lock` integritätsgeprüft und ohne Installationsskripte im
privaten Runtime-Verzeichnis installiert. Weitere Starts verwenden diesen Cache.
Container-Images installieren die Module bereits beim Build. Für andere
Offline-Installationen kann `FACTORY_OPENCODE_RUNTIME_DIR` auf ein entsprechend
vorbereitetes Verzeichnis zeigen; Quellen und Lockfile müssen exakt zum
Factory-Build passen. Die bisherige private `data/opencode/opencode.db` mit
Sessions und Zugängen wird unverändert weiterverwendet.
Startdiagnosen beider Instanzen stehen im jeweiligen privaten
`opencode-startup.log`.

Zustandslose Grenztests sind Teil des nativen Preflights. Zusätzlicher Test
gegen den echten gepinnten Loader, ohne Server oder Datenbank:

```sh
cd crates/factory-opencode/runtime
BUN_BE_BUN=1 /pfad/zum/opencode install --frozen-lockfile --ignore-scripts
BUN_BE_BUN=1 /pfad/zum/opencode test ./native-discovery.test.mjs
BUN_BE_BUN=1 /pfad/zum/opencode server.js --check
FACTORY_TEST_OPENCODE_MODULES="$PWD/node_modules" BUN_BE_BUN=1 /pfad/zum/opencode test \
  ../tests/native_access.test.mjs ../tests/native_provider_runtime.test.mjs
```

Die Provider-Tests verwenden die echten gepinnten Plugin-/Protokollmodule mit
In-Memory-Registries und simuliertem HTTP. Sie prüfen unter anderem Copilot-
Header, Protokollwahl und Kontenwechsel sowie Ollama-Kontextlimits und
Tool-/Bildfähigkeiten. Es werden weder Dienste noch Datenbanken gestartet und
keine echten Anbieteranfragen gesendet.

Der Server erzeugt dort auch `model.key`. Dieser Schlüssel gewährt ausschließlich
Zugriff auf den Modellkatalog und Modellaufrufe, nicht auf Zugangsdaten oder die
Verwaltungs-API. `dev-local.sh runner` verwendet die lokale Datei automatisch.
Für Remote-Runner die Datei geschützt bereitstellen. Freigegebene Runner
können alle zentral freigegebenen Zugänge nutzen.

Den Runner statt mit `--opencode-registration` mit
`--managed-opencode /pfad/runner-opencode.json` starten:

```json
{
  "port": 4098,
  "model_key_file": "/pfad/runner-modellschluessel",
  "config": "/pfad/runner-optionen.jsonc"
}
```

`config` ist optional. Ohne `binary` oder `FACTORY_OPENCODE_BIN` lädt der Runner
OpenCode beim ersten Start in seinen eigenen privaten Cache neben dem Journal.
Der Download ist auf Linux x86-64 und ARM64 verfügbar und braucht `tar` und
`gzip`. Bei jedem Start wird die Version geprüft; ein vorhandener Cache
benötigt keinen Download. Der Runner startet
einen eigenen Loopback-Prozess mit privaten HOME-/XDG-Verzeichnissen neben dem
Journal und ohne geerbte Provider-Umgebungsvariablen. Die Verbindung zur Factory
erfolgt für Modellaufrufe über HTTPS oder einen lokalen Tunnel. Der Katalog
wird regelmäßig aktualisiert. Ist der Gateway nicht erreichbar, gibt es keinen
lokalen Fallback. Der frühere implizite Start des persönlichen
OpenCode-Hintergrunddiensts entfällt auch für alte Runner; explizit
registrierte Alt-Instanzen bleiben kompatibel.

Das Runner-Image wird mit `docker build -f deploy/Dockerfile.runner -t yoloforge-runner:development .`
gebaut und bringt das geprüfte Binary samt Servermodulen bereits mit. Pro Container eine eigene
Runner-ID und ein eigenes persistentes `/data` für Journal, Worktrees und
OpenCode verwenden. Dem Runner außerdem seine Zugangsdaten und die Datei mit
dem Modellschlüssel bereitstellen. `--server` muss auf die vom Runner erreichbare
Factory-URL zeigen. Ein getrenntes Docker-Netz ersetzt kein HTTPS: Für zwei
Container ist eine erreichbare HTTPS-Adresse (z. B. per Reverse Proxy) oder
ein lokaler Tunnel nötig; `127.0.0.1` allein verweist auf den Runner-Container.

Implementer-, Orchestrator-, Supervisor- und Memorizer-Sessions laufen auf den
Runnern. Das zentrale OpenCode im Server verwaltet Zugangsdaten für die
Modell-Anbieter, führt aber keine Aufgaben aus.

## Workflow-Tool für Implementer

Das verwaltete Runner-OpenCode bindet `factory_handoff` ein. Es hat keine
Zielparameter und gilt ausschließlich für den aktuellen Intent in der
zugehörigen Top-Level-Implementer-Session. Reviewer, Merger, Directs,
Discussion-/Read-only-Sessions und Subsessions erhalten dieses Tool nicht.
Es ist keine Merge-, Tag- oder Deployment-Berechtigung.

Der Server pinnt die Unterstützung über `AgentSpec.factory_handoff` am Auftrag.
Alte Aufträge ohne dieses Feld bleiben kompatibel und erhalten kein vermeintlich
funktionierendes Tool. Ein neuer geeigneter Turn von einem aktualisierten Server
und ein aktualisierter verwalteter Runner sind erforderlich; nicht verwaltete
OpenCode-Instanzen verwenden weiterhin die manuelle Rückgabe im Kopfmenü.

Der Tool-Aufruf läuft als eigene Permission-Aktion durch den authentifizierten
Runner-Kanal. Die Factory prüft Session, Rolle, Runner, Ownership-Epoch und
aktuelle Ausführung. Sie speichert den Wunsch und bestätigt ihn ohne zusätzliche
Git-Rechte oder pauschale Tool-Freigaben. Ablehnungen liefern dem Modell eine
konkrete Fehlermeldung. Der Agent soll nach bestätigter Übergabe seinen Bericht
abschließen, nicht behaupten, dass Review, Merge oder Deployment bereits erfolgt
seien. In manuell geführten Sessions wartet er auf die entsprechende
Nutzerrichtung, statt jede fertige Antwort automatisch zurückzugeben.

Nach Turn-Ende muss der Runner einen erfolgreichen Review-Snapshot und den
lokal gesicherten Abschluss melden. Der Hintergrundexport des Archivs blockiert
die Übergabe nicht. Erst dann gibt die Factory die Session frei und
startet Review; Merger folgt nur nach der bestehenden Freigabe. Der Wunsch
überlebt Neustarts. Wiederholte Anfragen erzeugen keine zweite Übergabe.
Neuere manuelle oder eingereihte Nutzereingaben überholen ihn ausdrücklich:
zuerst deren Inhalt bearbeiten, danach gegebenenfalls erneut übergeben.
Ein fehlgeschlagener Turn oder fehlender Snapshot führt zu einem konkreten
Intent-Blocker mit Wiederaufnahmeaktion. Den Tool-Empfang gleicht der Runner
automatisch ab; das ist keine Nutzerentscheidung.

Die Kopfmenü-Aktion „An Factory übergeben“ steht auf Desktop und Android auch
für abgeschlossene Factory-Turns ohne manuelle Übernahme bereit, wenn der
Intent-Zustand eine Übergabe erlaubt. Sie prüft denselben gespeicherten
Review-Snapshot, offene Eingaben und laufende Aufträge wie die Tool-Übergabe.
Ein bereits laufender Review wird nicht doppelt gestartet.
Bei übergabebereiten manuellen Sessions steht dieselbe Aktion zusätzlich als
Link unter der Promptbox. Während weiterer laufender oder eingereihter Prompts
wird der Link ausgeblendet. Desktop und Android verwenden dafür die bestehenden
Übergaberegeln und denselben Übergabe-Endpunkt.

### Wiederaufnahme nach fehlerhaften Interaktionsereignissen

Der Fehler `definition.durable.aggregate` entstand in der älteren Factory-
Statistikdekoration, nicht im Übergabe- oder Frage-Tool: `permission.asked` und
`form.created` sind in OpenCode 2.4.1 flüchtige Ereignisse. `Bus.publishAll`
akzeptiert ausschließlich dauerhafte Ereignisse desselben Aggregats. Die
aktuelle Integration ruft zuerst unverändert `publish` auf und schreibt
Statistikdaten danach unabhängig. Fehler der optionalen Statistik dürfen die
native Frage oder Berechtigung nicht zurückrollen. Ein Upstream-Patch oder
eine Lockerung der Tool-Berechtigungen ist dafür nicht nötig.
Die Weiterleitung ist in `runtime/event-publication.js` von der Messung getrennt:
einzelne native Ereignisse bleiben einzelne Publikationen; native dauerhafte
Transaktionen bleiben unveränderte Batches mit ihren ursprünglichen Optionen.

Die isolierte Runtime wird aus ihren eingebetteten Dateien adressiert; geänderte
Integrationsdateien erhalten einen neuen Runtime-Pfad. Der verwaltete Runner-
Start ersetzt eine verifizierte verwaiste alte Runtime, ohne die persistente
OpenCode-Datenbank oder den Projektarbeitsstand auszutauschen.
Beide Container-Rezepte liefern dieselben Runtime-Dateien wie die native
Einbettung in `isolated_runtime.rs`, einschließlich Statistik-, Publikations-
und Kontinuitätsmodulen. Ein Paketierungstest vergleicht die vollständigen
Dateimengen; vorinstallierte Module mit altem Statistikcode werden auch bei
unveränderter OpenCode-Paketversion abgelehnt. Die Integration erfolgt damit
über die vorhandene Runtime-Vorbereitung bzw. Paketierung, nicht durch Änderungen
an laufenden Servern oder deren Datenbanken.

Die Übergabe behält nach einem Snapshot-Timeout dieselbe Command-, Stream- und
Session-Identität. Erst Turn-Ende, gesicherter Snapshot und bestätigte native
Antwort geben sie frei. Die Freigabe aktualisiert ausschließlich die noch
gehaltene, exakt zugehörige Quelle (`held=1`) und erzeugt nur bei erfolgreicher
Aktualisierung ein Übergabeereignis. Wiederholte Scheduler-Läufe führen dadurch
weder die Implementierung erneut aus noch erzeugen sie eine zweite Übergabe.

Historische `ValidationExhausted`-Fälle werden im Scheduler auf demselben
Implementer-Ergebnis erneut geprüft. Technische Reviewer-Fehler werden mit
dauerhafter Verzögerung wiederholt, konkrete Defekte automatisch nachgearbeitet;
eine Anzahl von Nacharbeiten ist keine ausdrückliche Nutzerentscheidung.
Alte aktive Review-Aufträge ohne die aktuelle Kontextversion werden ausgemustert,
nicht als Freigabe übernommen. Review und Nacharbeit bekommen chronologische
Nutzervorgaben einschließlich Antworten und eingereihter Prompts auch aus
automatischen Nacharbeitsturns. Spätere Korrekturen haben Vorrang; erledigte
externe Aktionen bleiben erledigt. Für YOLO-648 ist das regressionsgesicherte
Beispiel: **Projekt pausieren/fortsetzen und Verbrauch, nicht Verlauf**.
Die Wiederaufnahme greift erst mit der integrierten Korrektur im laufenden
Factory-/Runner-Workflow; sie verändert keine Live-Daten durch einen Testlauf.
Explizite Chat-Aufträge für Intents und Intent-Drafts sowie Folge-Intent-Vorschläge
stehen direkt als Briefing in der Antwort mit dem Link
`[Folge-Intent erstellen](yoloforge://direct/follow-up)`. Jeder Link beendet
genau einen Auftrag. Beliebig viele dieser Blöcke können in derselben Antwort
und über mehrere Antworten hinweg angeboten werden. Desktop und Android
öffnen damit das bearbeitbare Intent-Formular ohne Proposal-Tool oder zusätzlichen
Vorschlagslauf. Das Inline-Erstellungstool wird nicht mehr registriert.
Erst das Absenden des Formulars speichert den Intent.

Manuelle Chats sind von der Implementierungsübergabe getrennt: Sie arbeiten im
vorhandenen Checkout und bereiten keine Git-Snapshots, Reviews, Checkpoints,
Worktrees oder Veröffentlichungen vor. Git-Befehle des Agenten benötigen einen
ausdrücklichen Nutzerauftrag. Folge-Intents übernehmen nur das Briefing.
Der native Turn-Abschluss wartet nicht auf Git oder einen vollständigen
Historienexport. Die letzte Antwort wird unmittelbar gelesen; die vollständige
Verlaufskopie für Desktop und Android wird unabhängig im Hintergrund ergänzt.

Zusätzlicher zustandsloser Plugin-Test (Node.js ≥ 18):

```sh
node --test crates/factory-runner/tests/factory_handoff_tool.test.mjs
node --test crates/factory-opencode/runtime/event-publication.test.mjs
```

Die zweite Prüfung benötigt keine installierten OpenCode-Module und läuft
verbindlich in der nativen Preflight-Partition. Mit
`FACTORY_TEST_OPENCODE_MODULES=<absoluter Pfad zu den gepinnten node_modules>`
prüft zusätzlich
`node --test crates/factory-opencode/tests/interaction_tools_runtime.test.mjs`
das native Frage-Tool und den Factory-Übergabe-Plugin gegen die echten
Form-/Permission-Implementierungen. Speicherung, Transport und alle übrigen
Services sind explizite In-Memory-Fakes; weder operative Abhängigkeitsgraphen
noch Datenbank-Layer werden erworben. Geprüft werden Antwort, einmalige
Bestätigung, unveränderte Berechtigungsfehler und defekte optionale Statistik.

## Schnittstelle für die Oberfläche

Beim Verbinden mit einer Factory ohne Standardmodell zeigt der Desktop einen
Hinweis. **Zu den Modell-Anbietern** öffnet die passende Seite der
Factory-Einstellungen. Dort oben **OpenAI (ChatGPT)**
auswählen, **Hinzufügen** klicken und den Zugang benennen. Anschließend
die Anmeldung im automatisch geöffneten Browser mit dem angezeigten Code bestätigen. Die Factory
wartet im Anmeldedialog auf die Rückmeldung. Der Zugang erscheint
erst nach erfolgreicher Anmeldung und Modellabfrage in der Liste. Beim ersten
Zugang wählt die Factory automatisch ein Standardmodell aus dem Katalog, wenn
noch keines festgelegt ist. Der Hinweis führt zu **Default-Modelle**, wo sich
das Standardmodell und die optionalen Rollenmodelle ändern lassen. Der
Aufgaben-Dialog zeigt **Default** und das geerbte Implementer-Modell; die
Projekt-Rollen stehen unter **Projekteinstellungen → Modell-Anbieter → Agenten-Overrides**.
Einen abgelaufenen Zugang kann der Admin dort mit der gleichen
ChatGPT-Konto-ID erneut anmelden, ohne die Modellreferenzen umzuschreiben.

Für **Google Gemini**, **OpenRouter**, **Anthropic (Claude)** und **LiteLLM**
unter **Modell-Anbieter → Hinzufügen** einen Namen und den API-Schlüssel
eingeben. Bei **Ollama** kann der Schlüssel leer bleiben. Die Schlüssel
bleiben auf dem Server.

- **Google AI Pro oder Ultra:** In [Google AI Studio](https://aistudio.google.com/)
  das [monatliche API-Guthaben aktivieren](https://aistudio.google.com/docs/google-ai-plans#claim-api-credits),
  die Abrechnung für das Projekt einrichten und den
  [Gemini-API-Schlüssel](https://aistudio.google.com/apikey) in Factory eintragen.
  Das Browser-Kontingent des Abos gilt nicht für externe API-Aufrufe.
- **LiteLLM und Ollama:** Beim Hinzufügen die **Server-URL** eintragen, z. B.
  `http://litellm:4000` oder `http://localhost:11434`. Die Adresse muss vom
  Factory-Server aus erreichbar sein. Öffentliche Adressen benötigen HTTPS.
  Ohne Eingabe kann der Server wie bisher `FACTORY_LITELLM_URL` bzw.
  `FACTORY_OLLAMA_URL` als Vorgabe nutzen. Ollama zeigt nur Modelle mit
  Tool-Unterstützung.

**OpenCode (kostenlos):** Ohne Anmeldung oder API-Schlüssel unter **Modell-Anbieter**
hinzufügen. Factory übernimmt die verfügbaren kostenlosen Chat-Modelle mit
Tool-Unterstützung aus dem nativen OpenCode-Katalog. Verwaltete Runner verwenden
diesen Zugang direkt in ihrem eigenen OpenCode; sie brauchen dafür ausgehenden
Zugriff auf OpenCode. Kein automatischer Wechsel zu kostenpflichtigen Modellen.
Gratisangebote können sich ändern und manche behalten Eingaben zur
Modellverbesserung; siehe [OpenCode-Datenschutzhinweise](https://opencode.ai/docs/console/models#privacy).

### Claude Agent einrichten

**Claude Agent (OpenCode)** nutzt die [native OpenCode-Integration](https://opencode.ai/docs/claude-agent),
nicht den Factory-Zugang **Anthropic (Claude)**. OpenCode startet Claude Code
für Modellaufrufe und verwaltet weiterhin Sessions, Tools und Freigaben.
YoloForge installiert, authentifiziert und startet Claude Code nicht selbst.

1. Auf dem lokalen Runner Claude Code ab Version 2.1.248 installieren und in
   den `PATH` des OpenCode-Dienstes aufnehmen. Der Desktop übernimmt dafür unter macOS
   den `PATH` der Login-Shell (siehe [GUI](gui.md)). Unter dessen Benutzerkonto
   selbst anmelden. Bei einem verwalteten Runner das absolute Verzeichnis der
   Anmeldung explizit in der Runner-JSON (`--managed-opencode`) angeben,
   z. B. `"claude_agent_config_dir": "/home/operator/.claude"`. Das Verzeichnis
   muss dasselbe sein wie bei `claude auth login` (ggf. `CLAUDE_CONFIG_DIR` setzen).
   Bei einem Runner, den der Desktop angelegt hat, geht das ohne Datei: Der
   Dialog in Schritt 3 bietet Checkboxen für die **Factory und alle Runner**
   an (nur mit Admin-Zugang). Auch beschäftigte Runner können freigegeben werden.
   Mögliche lokale Freigaben sind vorausgewählt und
   lassen sich abwählen. Bestehende Freigaben sind angehakt und gesperrt; Abwählen
   widerruft also keine vorhandene Freigabe. Entfernte Dienste bleiben sichtbar,
   werden aber auf ihrem eigenen Rechner eingerichtet. **Speichern** trägt nur
   `claude_agent_config_dir` (Ordner aus `CLAUDE_CONFIG_DIR` oder `~/.claude`)
   in die `managed-opencode.json` dieses Runners ein; er meldet niemanden an und
    speichert kein Token. Die GUI startet den Runner mit seinem verwalteten
    OpenCode automatisch neu, sobald die Factory den Neustart im Leerlauf
    freigibt. Laufende Sessions und Aufträge werden nicht unterbrochen; die GUI
    versucht es währenddessen alle fünf Sekunden erneut. Auch früher gespeicherte
    Freigaben werden beim Verbinden automatisch aktiviert. Die Factory selbst
    muss dafür nicht neu gestartet werden. Ein Modellaufruf ist dafür nicht nötig.
    Katalogaktualisierungen allein verändern die Prozessfreigabe nicht. Die GUI unterscheidet
   gespeicherte Freigaben von einer bereits aktiven Claude-Integration.
   Dieser Eintrag ist die ausdrückliche Zustimmung, dass der Runner die
   Claude-Code-Anmeldung dieses Benutzers verwenden darf.
   Der Runner startet mit `--location local`; der verwaltete OpenCode-Dienst
   übernimmt keine persönlichen OpenCode-Logins.
   Unter macOS liegt die Claude-Code-Anmeldung im Anmelde-Schlüsselbund. Solange
   Claude Agent aktiv ist, verlinkt der Runner deshalb `~/Library/Keychains` in
   das isolierte `HOME` des verwalteten OpenCode und reicht `USER` durch. Damit
   ist der Anmelde-Schlüsselbund für alle Prozesse dieses OpenCode der
   Standard-Schlüsselbund, auch für Agenten-Shells (z. B. Git mit
   `credential.helper=osxkeychain`). Ein Runner ohne angemeldete
   GUI-Sitzung (launchd, SSH) kann einen gesperrten Schlüsselbund nicht nutzen.
2. Der Runner verknüpft Claude Agent in seinem OpenCode beim Start selbst mit
   dieser bestehenden Anmeldung (`connect/external`, Methode „Claude Code login“,
   wie `/connect` → **Claude Agent**), aber nur, wenn `claude_agent_config_dir`
   gesetzt ist. Dabei meldet sich niemand an, es startet kein Login und kein
   Token verlässt den Rechner. Ist Claude Code dort nicht angemeldet, legt
   OpenCode die Verknüpfung trotzdem an und meldet einige Sekunden später
   `needs_auth`; der Runner schreibt OpenCodes Hinweis dann ins Runner-Log (beim
   Desktop `factory-runner.log`). Nach `claude auth login` den Runner neu starten.
   Nach einem Neustart meldet OpenCode das nicht erneut und listet die
   Claude-Agent-Modelle auch ohne Anmeldung; erst ein Modellaufruf scheitert dann.
   > **Nur für den eigenen Runner.** Ein Runner mit `claude_agent_config_dir`
   > führt jeden ihm zugewiesenen Auftrag über das Claude-Abo seines Benutzers
   > aus. In einer Factory mit mehreren Benutzern darf ein solcher Runner nur
   > Aufträge dieses Benutzers bekommen; sonst laufen Aufträge anderer über sein
   > Abo. Dort ist für gemeinsame Rollen der API-Key-Zugang „Anthropic (Claude)“
   > zu verwenden.
3. Im Desktop als Factory-Admin **Factory-Einstellungen → Modell-Anbieter →
   Claude Agent (OpenCode) → Hinzufügen** wählen. Namen eingeben und die gewünschten
   Freigaben auswählen. Der Zugang wird auch ohne verfügbaren Modellkatalog unter
   **Vorhandene Zugänge** gespeichert und wartet dort auf Claude-Modelle eines Runners.
   Die Factory übernimmt die vom ersten bereiten Runner gemeldeten
   Claude-Agent-Modelle automatisch und aktualisiert die Liste, solange der Runner
   verbunden ist. Dabei wird kein Modell aufgerufen; Zugangsdaten bleiben lokal.
   Für weitere Freigaben einen bestehenden Zugang unter **Vorhandene Zugänge**
   bearbeiten. Eine bestehende Katalogquelle bleibt erhalten.
4. Unter **Factory-Einstellungen → Default-Modelle → Agenten Overrides** oder
   **Projekteinstellungen → Modell-Anbieter → Agenten-Overrides** das Modell
   explizit für **Orchestrator, Implementer, Reviewer, Supervisor oder Memorizer**
   wählen. Für einen einzelnen Intent lässt es sich auch in der Modellauswahl
   des Aufgabendialogs setzen. Jeder freigegebene lokale Runner mit frischem
   Claude-Modellkatalog kann Aufträge für die von ihm gemeldeten Modelle ausführen;
   die Katalogquelle ist keine exklusive Runner-Zuordnung.

Bei einer lokalen Factory können auch das Factory-Standardmodell und der zentral
ausgeführte Merger Claude Agent verwenden. Im selben Claude-Dialog die lokale
**Factory – Integrator und Default-Modell** auswählen und speichern. Die Desktop-App
merkt sich nur den Ordnerpfad und startet ihre Factory ab dem nächsten
YoloForge-Start mit der Freigabe; eine laufende Factory wird nicht unterbrochen.
Bei einer selbst gestarteten oder entfernten Factory stattdessen `factoryd` mit
`--claude-agent-config-dir <absoluter Pfad, z. B. ~/.claude>` auf demselben Rechner
und mit demselben Benutzer starten, der in Claude Code angemeldet ist. Der
Merger verknüpft Claude Agent im Factory-eigenen OpenCode dann mit dieser
bestehenden Anmeldung (`connect/external`, Methode „Claude Code login“); die
Factory speichert oder überträgt dabei kein Claude-Token. Ohne diese Option lässt sich Claude Agent nicht neu als
Merger oder Standardmodell wählen; ein bereits gesetzter Merger meldet im
Merger-Tab, dass die Option fehlt. Der Einrichtungsassistent bietet Claude Agent
bis dahin nicht als Default Model an und nennt den Grund, etwa den noch
ausstehenden YoloForge-Neustart. Lehnt die Factory das Speichern der
Default-Modelle ab, zeigt die Meldung ihre Begründung. Scheitert die Abfrage der
Factory-Freigabe, zeigt der Assistent den Fehler und wiederholt die Abfrage
automatisch; bis zur erfolgreichen Antwort bleibt „Weiter“ für Claude gesperrt,
andere Provider bleiben wählbar. YoloForge bietet keine eigene Claude-Anmeldung
an: Ist der Benutzer des Factory-Servers noch nicht angemeldet, etwa auf einem
entfernten Linux-Server, meldet er sich dort selbst in Claude Code an, z. B. per
SSH mit `CLAUDE_CONFIG_DIR=<Ordner> claude auth login`.

> **Nur für eine Factory mit einem einzigen Benutzer.** Die Option darf nur
> eine Factory verwenden, die ein einzelner Benutzer mit seinem eigenen
> Claude-Abo betreibt. Eine Factory mit mehreren Benutzern darf sie nicht
> setzen, weil dann Aufträge anderer über dieses Abo liefen; dort ist der
> API-Key-Zugang „Anthropic (Claude)“ zu verwenden.

Mit der Option kann jedes Projekt den Merger auf dieses Abo stellen, und das
Factory-eigene OpenCode erhält dessen `PATH` und
Zugriff auf den Login-Schlüsselbund. Ist eine Rolle auf Claude Agent festgelegt,
wird der Intent ausschließlich auf dem zugeordneten Runner gestartet. Ist dieser
offline, bleiben seine zuletzt erkannten Modelle sichtbar und der Intent wartet.
Es gibt keinen automatischen Kontowechsel. Meldet OpenCode ein Modell nicht mehr,
verschwindet es aus der Auswahl; bereits gespeicherte Modellbindungen werden
nicht auf ein anderes Modell umgestellt.

**OpenCode Console:** Separater, kostenpflichtiger Zugang. In der
[OpenCode Console](https://opencode.ai/console) anmelden, Guthaben hinterlegen und
den API-Schlüssel in Factory eintragen. Der Schlüssel bleibt auf dem Server.
Factory listet die kostenpflichtigen Chat-Modelle des Console-Workspaces mit
Tool-Unterstützung auf; OpenCode Go ist ein separates Abo und nicht enthalten.

**GitHub Copilot:** Unter **Modell-Anbieter** direkt **GitHub Copilot** auswählen,
einen Zugang benennen und im Browser den angezeigten Gerätecode bestätigen.
Factory nutzt die GitHub.com-Anmeldung von OpenCode. Das GitHub-Konto braucht
Copilot-Zugriff; LiteLLM und ein API-Schlüssel sind nicht nötig. GitHub
Enterprise mit eigenem Anmeldehost ist noch nicht angebunden.

Für die zusätzlichen Anbieter müssen Factory-Server, Desktop und Runner aktualisiert sein.
Der Papierkorb entfernt einen Zugang nach Bestätigung samt gespeicherten
Zugangsdaten und zugehörigen Standard- und Rollen-Einstellungen. Solange ein
offener Intent auf diesen Zugang festgelegt ist, kann er nicht gelöscht werden.

Die Control-API verwendet die normale Factory-Anmeldung. Typen stehen in
`crates/factory-protocol/src/models.rs`.

1. `GET /v1/model-settings` liefert den Katalog und die Factory-Defaults.
2. Als Admin einen neuen Zugang mit
   `POST /v1/model-settings/accesses/{access}/openai/oauth/start` anstoßen.
   `access` ist `factory-openai-<UUID>`, der Body ist `{"name":"OpenAI Arbeit"}`.
   Antwort: `attemptID`, `url`, `instructions`, `mode`. Den Browser-/Device-
   Login anzeigen; diese Werte nicht persistieren oder protokollieren.
   Danach `POST .../openai/oauth/complete` mit `{"attempt_id":"…","code":null}`
   (bei `mode: "code"` den Code einsetzen). Die Factory verknüpft den Login
   dauerhaft mit der Zugangs-ID und lädt den Modellkatalog von OpenCode.
   Für ein zweites Konto eine neue Zugangs-ID anlegen; keine aktive
   Konto-Umschaltung pro Lauf.
3. `GET /v1/model-settings/accesses/{access}/status` zeigt `not_connected`,
   `ready` oder `unavailable`. `ready` bedeutet, dass ein nicht abgelaufener
   Login vorhanden ist, nicht, dass der Provider einen Modellaufruf bestätigt hat.
   Wenn die Factory den ersten Default setzt, liefert die Login-Antwort
   `automatic_default`. Für Änderungen `PUT /v1/model-settings` verwenden.
4. `GET/PUT /v1/projects/{id}/models` liest/ändert die vier optionalen
   Projekt-Rollenmodelle. `POST /v1/tasks/submit-with-model` nimmt
   `{"submission":{…},"implementer":null}` an; `null` ist **Default**.
   Eine konkrete Auswahl ist `{"access_id":"…","model_id":"…"}`.
   `GET /v1/tasks/{id}/models` zeigt die gespeicherte Auflösung.

Reihenfolge: Aufgabenauswahl (Implementer) → Projektrolle → Factory-Rolle →
Factory-Standardmodell. Die vier Ergebnisse werden beim Einreihen gespeichert.
Der Memorizer hat eine eigene Modellauswahl unter **Default-Modelle** und in den
erweiterten Projekteinstellungen. Ältere Aufgaben ohne Memorizer-Modell
übernehmen bei der Auswertung die dann gültige Projekt-/Factory-Auswahl.
Bei einer abweichenden Modellauswahl werden vorhandene Sessions nicht
wiederverwendet. Beim ersten Standardmodell werden bisher nicht zugewiesene
Legacy-Promptaufgaben einmalig daran gebunden, statt sie erneut einzureihen.

## Abnahme und Grenzen

Die Rust-Gateway-Tests verwenden simulierte OAuth-/Responses-Endpunkte.
Ein separater Test startet ein echtes isoliertes OpenCode 2.4.1 ohne
Provider-Logins. Die echte ChatGPT-Abnahme mit zwei Konten und echten
Modellaufrufen steht noch aus; siehe
[Spike](../spikes/opencode/managed_access/README.md).

Die automatische OAuth-Token-Erneuerung für ChatGPT fehlt; abgelaufene Zugänge
blockieren ohne Kontowechsel.
Die zentrale OpenCode-Datenbank bleibt der Credential-Speicher. API-Schlüssel
und OAuth-Tokens werden nicht an Runner übergeben. Der native Gratiszugang
braucht keinen Eintrag im Credential-Speicher.
