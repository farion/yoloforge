# YoloForge: Installation, Gerätezugang und Wiederherstellung

Zielrepository: `farion/yoloforge`. GitHub-Veröffentlichung: Commit → Tag → Push →
GitHub Release → Ansible des Betreibers lädt das neueste vollständige Release
und installiert es. Der SSH-Alias ist `rs9tm`; der Entwicklungsagent führt dort
keine Deployments aus. Ein GitHub Release veröffentlicht lediglich Artefakte.

## Factory-Release auf rs9tm

GUI und Runner verwenden beim Server-Upgrade die bereits vorhandenen
Main-Sync- und Release-Endpunkte. Ein neuer Tag-Endpunkt ist keine Voraussetzung
für die Veröffentlichung des Updates oder den Release-Start.

### Modellwechsel bei wartenden und laufenden Intents

Wartende, noch nicht gestartete Intents ändern ihre Implementer-Auswahl über
`PUT /v1/tasks/{id}/models` mit der aktuellen Intent-Revision. Der Auftrag bleibt
eingereiht: Prompt, Anhänge, Runner-Zuordnung, Routing, Wartebeginn und die
Modellzuweisungen anderer Rollen bleiben erhalten. Desktop und Android verwenden
dafür die bestehende Modellauswahl; der Server kündigt
`intent-model-selection-v1` als Fähigkeit an.

Gestartete Ausführungen verwenden weiterhin die Session-Einstellungen und deren
dauerhafte Zustellung. Ein Modellwechsel gilt ab der nächsten nativen
Turn-Grenze, ohne laufende Tools abzubrechen. Das ursprüngliche Command-Profil
bleibt als historische Auftragszuweisung erhalten; es ist nach der
Promptzustellung kein Merkmal der Session-Identität. Session-ID,
Factory-Eigentümer und Arbeitsverzeichnis werden weiterhin geprüft.
Nach einem Runner-Update werden erhaltene Sessions erneut abgeglichen, sodass
auch vor dem Update abgeschlossene Antworten in den regulären Review übergehen.

### Archivabfragen und native Nachrichten-Metadaten

Factory-Schema 159 und Runner-Journal 36 erhalten freie native
Nachrichten-Metadaten (einschließlich `metadata.agent`) als typisierte relationale
Werte. Bisherige feste Metadaten-Spalten bleiben lesbar; neue Nachrichten speichern
Metadaten nicht zusätzlich in diesen Spalten. Factory und Runner gemeinsam
aktualisieren, damit beide denselben nativen Archivvertrag verwenden.

Schema 160 ergänzt den partiellen Index für Root-Nachrichten einer Session.
Archivcursor und paginierte Rohhistorien lesen jede Quell-Session getrennt mit
einem indexgestützten Limit und führen erst danach die Ergebnisse zusammen.
Leere oder ältere Sessions verursachen dadurch keinen globalen Archivscan.

### Scheduler, Löschplanung und Desktop-Leseprojektionen

Die Kapazitätsentscheidung berücksichtigt die erhaltene Intent-Herkunft offener
Commands auch dann, wenn die Intent-Zuordnung bereits entfernt wurde. Solche
verwaisten Aufträge reservieren keinen Implementer-Platz mehr. Die vorhandene
Runner-Stoppverarbeitung bleibt unabhängig davon erhalten; gemeinsam zugeordnete
Arbeit mit mindestens einem verbleibenden Intent behält ihren Platz.

Fehlt eine Archiv-Empfangsbestätigung, obwohl native Nachrichten bereits
gespeichert sind, kann die Factory die nächste erhaltene Runner-Outbox oberhalb
der letzten gespeicherten Revision wieder annehmen. Nachrichten und Revisionen
werden nicht neu nummeriert. Bestehende Empfangsbestätigungen, Reihenfolge,
Eigentümerprüfung und die Sperre abgeschlossener Archivscans bleiben wirksam.
Die Korrekturen gehören zum Factory-Server. Nach dessen regulärem Update laufen
erhaltene Runner-Outboxes ohne erneutes Absenden des Nutzerauftrags weiter.

Schema 173 ergänzt indexgestützte Zugriffe auf aktuelle Scheduler-Zuordnungen
und die letzten Events einer betroffenen Lösch-Scope. Die Kapazitätsberechnung
beginnt bei offenen Commands und aktiven Intent-Zuordnungen, nicht bei allen
historischen Streams. Der Scheduler gibt die Schreibsperre zwischen Projekten
frei und lädt die jeweilige Policy vor der Zulassung erneut unter der Sperre.

Die Löschplanung liest Historie und Anhänge vor dem schreibenden Abschnitt.
Nur Änderungen an den betroffenen Intents, Commands, Session-Referenzen und
Archiven verwerfen ihren Plan; fremde Projekt-Events starten ihn nicht neu.
Die Suche nach einer fremden Anhangkopie verwendet Digest-Indizes und endet
beim ersten Treffer. Eigentums- und Shared-Session-Prüfungen bleiben wirksam.

Ein eigenständiger Worker berechnet Präsenzdaten, Navigationszähler und
ungefilterte Overview-Zähler auf einer reservierten Leseverbindung. Requests
lesen atomar veröffentlichte In-Memory-Projektionen, ohne deren Berechnung
auszulösen oder darauf zu warten. Eine geänderte Projektion veröffentlicht
`desktop.aggregates`, damit verbundene Clients auch nach dem letzten
Quell-Event die aktualisierten Zähler laden. Ansichten liefern ihre verfügbaren
Inhalte auch vor der ersten Projektion; optionale Aggregate werden nach der
Hintergrundaktualisierung ergänzt. Nur ein expliziter Zähler-Endpunkt ohne
fertige Projektion antwortet mit HTTP 503 und wird automatisch erneut gelesen.

Factory und Runner gemeinsam aktualisieren: `session_purging` beendet
historische Archiv- und Statistikimporte einer vorbereiteten Löschung.
Importcursor und lokale Session-Daten bleiben bis zum regulären Löschauftrag
erhalten. Eine Import-Sperre bestätigt niemals eine erfolgte lokale Löschung.
Historische Archivabfragen prüfen den ursprünglichen Ausführungsbesitzer,
nicht einen späteren Besitzer des Streams.

### Release-Builds

Release-Builds verwenden persistente Cargo-/Build-Caches unter
`FACTORY_PROJECT_CACHE/release-native` (außerhalb der Factory unter
`<Git-Common-Dir>/release-native`). Container-Image-ID beziehungsweise native
Rust-Toolchain und Zielplattform trennen die Caches; gleichzeitige Builds
derselben Partition werden gesperrt. Der Serverpfad baut nur `factoryd` und
`factory-runner`, nicht die Desktop-GUI. Der bestehende Upload liefert weiterhin
beide Pakete. Ein lokales Runner-Upgrade baut ausschließlich den Runner für
die Host-Plattform; ein reines Android-Release startet keine nativen Builds.

Der Release-Check baut nach erfolgreichen Prüfungen direkt die später
verwendeten Binaries. Unveränderliche Artefaktverzeichnisse enthalten Commit,
Produkt, Builder und SHA-256-Prüfsummen; Upload und lokaler Runner-Tausch prüfen
und verwenden diese Dateien ohne erneute Kompilierung. Fehlende oder veränderte
Artefakte stoppen die Übergabe. Beim erneuten Release-Check werden beschädigte
Artefakte neu gebaut. Ein unveränderter Commit mit intakten Artefakten benötigt
keinen weiteren Release-Build; die vorgesehenen Tests laufen weiterhin.
Server und lokaler Runner werden bei gemeinsamer Auswahl getrennt gebaut,
damit Container-ABI und Host-Plattform nicht versehentlich vermischt werden.

### Reviewer- und Git-Sperren-Recovery ausrollen

Der Quellstand des Releases 0.2.141 enthält weder die Ersetzung eines beendeten,
gestoppten Reviewer-Controllers noch die automatische Indexsperren-Recovery.
Später nach Factory main synchronisierte Korrekturen verändern dieses bereits
gebaute Release nicht. Für ein Update ist der Quellcommit des neuen Releases
maßgeblich, nicht nur die angezeigte Versionsnummer.

Die Reviewer-Korrektur gehört zum Factory-Server: Neue Reviews erhalten einen
frischen Controller, wenn der bisherige beendet, aber noch gestoppt ist. Frühere
Reviews und ihre Stop-Anforderungen bleiben erhalten; aktive Reviewer werden
nicht ersetzt.

Die Git-Korrektur gehört zur gemeinsamen Checkout-Bibliothek und muss mit den
betroffenen Runnern beziehungsweise Desktop-Clients ausgeliefert werden.
Unter Linux werden verwaiste Indexsperren erst nach Ruhefrist, Prozessprüfung
und atomarer Kernel-Schreib-Lease entfernt. Zombie-Prozesse gelten nicht als laufende
Git-Vorgänge. Nicht lesbare fremde Prozess-Deskriptoren verhindern die Recovery
nicht; offene Sperrdateien bleiben durch die Kernel-Lease geschützt. Index,
Branch und Arbeitsdateien werden für diese Recovery nicht zurückgesetzt.

Gezielte datenbankfreie Regressionstests:

```sh
cargo test --locked -p factoryd --lib store::validation::stateless_
cargo test --locked -p factory-platform --lib
```

### Lokalen Runner ohne Neustartsperre ersetzen

Ein ausdrücklich angeforderter Runner-Neustart ist eine lokale Prozessaktion.
Aufträge, wartende Eingaben, pausierte Sessions, eine fehlende Factory-Verbindung
oder die Factory-Rolle verhindern ihn nicht. Die GUI beendet ausschließlich den
über seine lokale Steuerung identifizierten Runner und startet die aktuelle
Programmdatei mit derselben Runner-ID, demselben Zugang und demselben Journal.
Laufende Arbeit wird dabei unterbrochen und anschließend wieder aufgenommen.
Die neue Prozessinstanz wird lokal bestätigt; eine Factory-Freigabe ist nicht
erforderlich. Migration 151 entfernt die bisherige Neustart-Lease-Tabelle und
deren veraltete Reservierungen. Die bisherigen Sperr-Endpunkte entfallen.

### Versionscommits nach Factory main zurückführen

Release-Skripte laufen in einem erhaltenen, isolierten Release-Checkout. Ein
dort erzeugter Versionscommit aktualisiert Factory main nicht durch den
Deployment-Erfolg allein. Der Runner hält bei erfolgreichem Skriptabschluss den
Ergebniscommit unveränderlich fest und führt ihn über die reguläre
Factory-Projektintegration einschließlich Validierung zurück. Erst die
Integration aktualisiert Factory main und damit die persönlichen lokalen Kopien.
Unversionierte Artefakte und unfertige Änderungen werden nicht automatisch
committet oder überschrieben.

Die Rückführung läuft unabhängig von Deployment, dessen Ausführungslease und
Engineer-/Validierungsarbeit. Die Factory hält genau eine relationale
Rückführungsquittung pro Release mit Verweis auf dessen Integration. Ohne neue
Commits genügt eine Quittung ohne Bundle und zusätzliche Validierung.
Neustarts und verlorene Upload-Antworten
erzeugen weder ein zweites Deployment noch eine zweite Ergebniseinreichung.
Nach dem gemeinsamen Update von Factory und Release-Runner werden auch bereits
erfolgreiche Releases aus erhaltenen Runner-Checkouts automatisch nachgeholt.
Ein vor dem letzten Statusbericht festgehaltenes Erfolgsergebnis bleibt auch
nach einer durch Factory-Neustart abgelaufenen Release-Lease rückführbar.
Unvollständige Commits eines tatsächlich fehlgeschlagenen Skripts werden dadurch
nicht als erfolgreiches Release-Ergebnis ausgegeben.
Fehlt der ursprüngliche Checkout, nennt das Release-Protokoll den konkreten
Speicherfehler; der Runner versucht nur die Rückführung erneut, nie das Skript.

### Manuelle Chats ohne Scheduler-Sync-Abhängigkeit

Ein neuer Chat auf einem ausdrücklich gewählten Runner benötigt keine frische
Sync-Quittung des automatischen Schedulers und keinen `PrepareWorkspace`-Auftrag.
Er verwendet direkt den vorhandenen Projektordner aus der Zuordnung des gewählten
Runners (lokaler Projektpfad, Projektkopie oder lokales Projekt-Setup), nicht einen
Chat-Worktree oder eine zusätzlich erzeugte Runner-Arbeitskopie. Aktueller Branch,
Index und vorhandene Änderungen bleiben unangetastet. Der Start hängt weder vom
Runner-Speicherverzeichnis noch von einer Main-Branch-Prüfung ab. Fehlt ein
zugeordneter Projektordner, wird dies konkret als Konfigurations- bzw.
Verzeichnisfehler gemeldet, ohne Endlosschleife.
Die automatische Intent-Zuteilung behält ihre bisherigen
Sync-Prüfungen. Factory und Runner gemeinsam aktualisieren; Desktop und Android
verwenden denselben API-Ablauf.

### Historischer Project Engineer (entfernt)

Der Project Engineer wurde entfernt. Es gibt keinen Engineer-Systemprompt,
keine native Engineer-Registrierung und keinen Agentwechsel zu dieser Rolle
mehr. Die folgenden Angaben dokumentieren ausschließlich den Altbestand;
neue Aufträge laufen über Chats beziehungsweise den regulären Intent-/Release-Ablauf.
Vorhandene Historien und Dateien bleiben erhalten.

Ab Schema 130 und Capability `factory-owned-engineer-v1` arbeitet der manuelle
Project Engineer in der vorhandenen Factory-OpenCode-Laufzeit. Pro Projekt bleibt
ein dauerhaftes Repository unter `factory-engineer/<Projekt-ID>/repository` im
Projekt-Git-Datenverzeichnis erhalten. Es gibt keinen Worktree pro Auftrag,
keinen zusätzlichen Runner und keinen zusätzlichen Dienst.
Die zentrale OpenCode-Laufzeit behält ihre deaktivierte Projekt-Konfigurationssuche.
Factory-generierte Agenten-, Provider- und Tool-Konfigurationen werden pro
kanonischem Workspace ausdrücklich aus dem privaten Laufzeitverzeichnis
`config/opencode/locations/<Workspace-Hash>.json` geladen. Eine `opencode.json`
neben dem Repository reicht dafür nicht aus. Repository- und Elternkonfigurationen
werden dadurch nicht als zentrale Dienstkonfiguration freigegeben.
Vor dem Session-Start beziehungsweise Agentwechsel prüft der Worker die native
Engineer-Registrierung am konkreten Workspace. Während einer noch ausstehenden
Konfigurationsübernahme wird kein Modellprompt eingereicht.
Neue Engineer-Prompts benötigen ebenfalls keine historische
`PrepareWorkspace`-Quittung. Vor der nativen Zustellung wird dieselbe
Projektworkspace geöffnet. Folgeprompts lösen keinen Git-Aufruf aus: kein Fetch,
Branchwechsel, Tag-Abgleich, Fast-forward, Commit oder Ergebnis-Snapshot.
Nur ein noch nicht vorhandener Workspace wird einmalig aus dem bestätigten
Factory-Projektstand eingerichtet.

Desktop und Android zeigen für den Engineer **Factory** statt einer Runner-Auswahl.
Offline-Laptops, fehlende Runner-Sync-Quittungen, andere Integrationen und noch
nicht kopierte Archivseiten verhindern keinen neuen Engineer-Turn. Nur ein
bereits laufender Turn derselben Engineer-Session wird nicht unterbrochen.
Ein ausdrücklich pausiertes Projekt bleibt pausiert.

Vorhandene lokale Engineer-Verläufe und Dateien werden nicht verschoben oder
gelöscht. Beim nächsten Prompt beziehungsweise automatisch bei bereits
wartenden Eingaben beginnt eine neue Factory-Session. Unangenommene
Runner-Aufträge werden vor dem Runner-Start abgesichert übernommen; bereits
angenommene native Turns werden weder wiederholt noch als beendet ausgegeben.
Die alten Sessions bleiben über die Session-Auswahl erreichbar.

Der Engineer darf auch mit geändertem Branch, Index und Arbeitsdateien
weiterarbeiten. Ein abgeschlossener nativer Turn ist ohne Git-Erfassung,
Validierung, Integration oder Release abgeschlossen. Solche Aktionen benötigen
einen gesonderten ausdrücklichen Auftrag; Antworten lösen sie nicht aus.
Der Engineer hat einen eigenen Worker, damit langsame Integrator-Arbeit keine
Chat-Zustellung verzögert. Beide verwenden dieselbe native OpenCode-Anbindung.
Uncommittierte Dateien bleiben für die nächsten Eingaben erhalten. Bereits
angeforderte Releases behalten ihre Idempotenz und verwenden echte
Release-Runner, nicht die interne Factory-Executor-Kennung.

„Neue Engineer-Session“ stoppt den bisherigen Turn, verwirft dessen wartende
Nachrichten und eröffnet einen leeren Gesprächskontext im selben Workspace.
Frühere Sessions bleiben in der Session-Auswahl lesbar. Keine Arbeitsdateien,
Archive, Integrationen oder Releases werden gelöscht. Alte Ausführungen werden
vor dem nächsten schreibenden Turn tatsächlich gestoppt.
Die Aktion nutzt `POST /v1/projects/{id}/agents/engineer/reset`; ältere Server
antworten darauf mit 404 statt versehentlich einen Verlauf zu löschen.

OpenCode-HTTP-400/401/403 und andere dauerhafte Anfragefehler werden nicht
unverändert wiederholt. Die Diagnose enthält Methode, API-Pfad und verfügbare
Validierungsfelder, aber keine Anfragewerte, Passwörter oder rohen Fehlertexte.
Transportfehler und vorübergehende 408/409/425/429/5xx behalten ihre Wiederholung.
Auch die native Modellzuordnung (`native-auth/bind`) verwendet diese typisierte
Fehlerbehandlung. Der bekannte RPC-Code `rpc.unavailable` bedeutet eine noch
nicht verfügbare Registrierung und bleibt auch bei HTTP 400 vorübergehend.
`rpc.invalid_input` und andere dauerhaft abgelehnte Anfragen werden dagegen
beendet, nicht als identische Anfrage endlos wiederholt.

Tab- und Promptleistenstatus kommen aus derselben unabhängigen
`desktop/tab-status`-Abfrage gespeicherter Laufzeitfakten. Deren Ziele sind
stabile Direct-/Intent-IDs, nicht die gerade sichtbare Ausführung. Ein View-
oder Archivresponse, Phasenwechsel oder Tabwechsel ändert diese Beobachtung
nicht und löst keine zusätzliche Statusabfrage aus. Ausdrückliche
Prompt-Schreibquittungen verwerfen ältere Statusantworten.

Ein fehlgeschlagener Implementer-Turn kann unmittelbar durch den bestehenden
Recovery-Ablauf diagnostiziert werden. Ein noch unvollständiger Export seiner
nativen Historie blockiert diese Diagnose nicht; Archivzustellung läuft separat.

Auch der automatische Wiederanlauf eines gestoppten Implementers wartet nicht
auf `final_scan_complete`. Manuelle Gesprächsführung ist kein Stopauftrag:
Technische Unterbrechungen werden in derselben Session und auf demselben
Worktree fortgesetzt, ohne automatische Übergabe oder Review. Ausdrückliche
Stop-, Pause-, Abbruch- und Session-Schließaufträge sperren die automatische
Fortsetzung weiterhin. Diese Sperren werden vor der begrenzten Kandidatenauswahl
und erneut bei der Einreihung geprüft; alte gestoppte Sessions können andere
Recovery-Aufträge dadurch nicht verdrängen.

Ein lokal gespeicherter Sendeversuch ist keine Prompt-Annahme durch OpenCode.
Fehlt der exakte Recovery-/manuelle Implementer-Prompt sowohl im Nachrichtenverlauf
als auch in der Inbox, verwendet der Runner denselben Zustellungsabgleich wie
Chat und Engineer: unveränderliche Nachrichten-ID, Text und Anhänge beibehalten;
vor jeder erneuten Zustellung erfolgreiche native Lesezugriffe und eine inaktive
Session ohne offene Fragen voraussetzen. Bereits vorhandene Nachrichten werden
nicht erneut ausgeführt. Die unterbrechbare Zustellung bleibt mit `resume=false`
gestuft, sodass ein Nutzerstopp auch während dieses Wiederanlaufs wirksam bleibt.

Der Factory-Engineer überträgt vor seiner Abschlussquittung den aktuellen nativen
Verlaufsschwanz samt ursprünglichem Nutzerprompt und Antwortmetadaten. Liegt der
Prompt außerhalb der begrenzten Live-Seite, wird genau diese native Nachricht
ergänzt; der vollständige Historienexport läuft weiterhin separat. Desktop ordnet
eine vorläufig angezeigte Eingabe anhand ihrer Ausführung vor deren Ergebnis ein,
spätere Eingaben dahinter. Eine neue wartende Eingabe darf die bereits fertige
Antwort nicht ausblenden. Sobald die nativen Nachrichten eintreffen, ersetzen sie
die vorläufigen Einträge ohne doppelte Antwort oder vertauschte Reihenfolge.

Der Live-Kanal eines Implementers wird erst nach Übertragung des vollständigen
nativen Antwortendes geschlossen. Das gilt auch für manuelle Fortsetzungen
innerhalb eines Intents: `manual_turn` macht daraus keinen Agenten mit der Rolle
`direct`. Die Abschlussaktualisierung läuft vor Snapshot-/Ergebnisverarbeitung
über denselben idempotenten Archiv-Outbox-Pfad wie die vorherigen Teilstücke.
Die spätere vollständige Historienzustellung ersetzt diesen Streamabschluss
nicht. Dafür sind weder neue Nutzerprompts noch View-/Statusrequests erforderlich.

Factory/API, Desktop und Android gemeinsam aktualisieren. Kein manuelles
Umhängen einer Laptop-Session und keine Datenbanksicherung erforderlich.

Zusätzlich zu Projektwissen, freigegebenen Werten, Runner-Liste und maskierten
Runner-Logs stehen dem Engineer 16 native Projekt-/Verwaltungswerkzeuge bereit:
Projektkontext, Intent- und Session-Listen, Zustände, Verläufe, OpenCode-Logs,
Factory-Projektereignisse, Intent-Erstellung und -Aktionen, Session-Prompts und
Unterbrechungen sowie Validierungshistorie und Release-Übersicht/-Details/-Start.
Rohes stderr/journald des Factory-Servers ist kein projektgebundener Log und
wird nicht durch diese Schnittstelle ausgegeben.

Die Werkzeuge verwenden `POST /engineer-runtime/{runner}/{command}` mit dem
bestehenden kurzlebigen Run-Grant. Der Server verlangt den Factory-Actor,
die aktive Engineer-Rolle und denselben Projektkontext; gestoppte/geschlossene
Sessions und fremde Projekte werden abgewiesen. Andere Rollen und Subagents
erhalten diese Tools nicht. Es gibt keinen Admin-Token und keine neue
Berechtigungstabelle. Änderungen nutzen die vorhandenen idempotenten
Factory-Abläufe, Revisions- und Zustandsprüfungen. Kein MCP wird benötigt.
Prompt-/Interrupt-Aktionen behalten die bestehenden Beschränkungen für manuelle
Sessions; automatische Factory-Agenten werden dadurch nicht fernsteuerbar.

### Keine projektweite Runner-Zuordnung

Ab Schema 129 gibt es keine feste Runner-Zuordnung eines Projekts mehr.
Die Migration entfernt alte `runner_mapping`-Beschränkungen und deren
übernommene Scheduler-Policy-Einträge. Registrierte Arbeitskopien bleiben erhalten.
Das alte API-Feld wird für bestehende Clients weiterhin angenommen, aber ignoriert;
es kann keine neue Bindung erzeugen. Desktop und Android bieten diese Einstellung
nicht an. Validierungen können von jedem geeigneten registrierten Projekt-Runner
übernommen werden, unabhängig von Offline-Arbeitskopien.

Explizite Runner-Wahl einzelner Intents und die Runner-Zuordnung bestehender
Sessions bleiben erhalten. Ein bereits auf einem Offline-Runner gestarteter Chat
wird nicht unter Verlust seines Arbeitsstands auf einen anderen Runner verschoben.

### Kurzzeitige OpenCode-Verbindungsfehler

Bei einer verlorenen HTTP-Bestätigung von `factory_handoff` gleicht der Runner
die gespeicherte Berechtigungsantwort automatisch mit dem ursprünglichen
nativen Tool-Aufruf ab. Nur derselbe erfolgreich abgeschlossene Handoff-Aufruf
mit denselben Nachrichten-/Tool-IDs und leerer Eingabe bestätigt die Übergabe.
Das repariert auch bereits wartende Übergaben nach einem Runner-Neustart:
Die alte Freigabe blockiert den Review-Snapshot nicht mehr. Es wird weder eine
Berechtigung erneut erteilt noch ein Modellturn wiederholt. Andere verschwundene
Berechtigungen werden dadurch nicht freigegeben. Für diesen Fix genügt ein
Update des betroffenen Runners; keine Datenmigration oder Clientänderung.

Ein fehlgeschlagener Erreichbarkeitstest oder nativer Lesezugriff ist kein
Ausführungsergebnis. Der Runner schreibt den Fehler ausschließlich ins Log,
behält den letzten bestätigten Intent-/Turn-Zustand und versucht die Beobachtung
im normalen Round-robin erneut. Dabei läuft der Runner weiter; er startet weder
OpenCode neu noch sendet er den Prompt ein zweites Mal. Sobald die API wieder
antwortet, übernimmt er den tatsächlich beobachteten Zustand derselben Session.

Der Fix erfordert ein Runner-Update. Factory/API, Desktop und Android müssen
für die aktuellen gemeinsamen Zustandsbezeichnungen ebenfalls aktualisiert
werden. Echte fehlende native Ausführungsbelege bleiben getrennt von
Verbindungsfehlern; sie erlauben keine automatische Wiederholung.

### Gemeinsamer typisierter Intent-Zustand

Der Zustandsvertrag steht in `shared/intent-states.tsv`. Rust-Typen und der
Android-Vertrag werden daraus generiert; `docs/intent-states.md` enthält die
vollständige Zustandsliste einschließlich Overview-Zuordnung.
`routing_note` ist ausschließlich eine unverändert erhaltene Erläuterung,
kein zweiter Status und keine Aktionsfreigabe. Insbesondere dürfen weder
Desktop noch Android aus einem Textpräfix oder einem Fragezeichen einen
fachlichen Zustand rekonstruieren.

Die Umstellung erfordert Server, Runner, Desktop-GUI und Android mit
`typed-intent-state-v7` für Validierung, Reparatur und explizite Bug-Zustände nach dem Review. Alte und neue Zustandsermittlung dürfen nicht
unbemerkt gemischt werden; fehlende Unterstützung erfordert ein explizites
Update. Unbekannte Zustandskennungen werden nicht als „Eingereiht“ oder
als anderer Ersatzstatus interpretiert. Ein Statuswechsel erlaubt weiterhin
keinen Eingriff ohne die üblichen Eigentums-, Revisions- und Git-Prüfungen.
Auch Runner müssen die neuen Zustände in ihren explizit angeforderten
Ausführungskontexten lesen können; nur den Server zu ersetzen genügt nicht.

Der Status „Wartet auf Abnahme“ läuft nicht ab. Die Factory speichert die
ausdrückliche Abnahme als Zustandswechsel; historische `done`-Einträge bleiben
im Archiv.

Der Katalog lässt sich ohne Datenbank, Dienste oder Benutzer-GUIs prüfen:

```sh
python3 scripts/generate-intent-states.py --check
(cd android && ./gradlew --no-daemon :app:testDebugUnitTest --tests dev.yoloforge.mobile.IntentStateContractTest)
cargo test --locked -p factory-core intent_state::tests
cargo test --locked -p factory-protocol --features client intent_state_contract_tests
```

Diese Vertragsprüfungen ersetzen nicht die gezielten, ausdrücklich
freizugebenden Datenbanktests für Migration und Zustandsübergänge.

### Maßgeblicher Factory-Stand

Ab Schema 91 schließt die gespeicherte Factory-Integration den Git-Anteil eines
Intents ab. Persönliche Arbeitskopien und sämtliche Runner-Abgleiche sind davon
unabhängig: lokale Änderungen, abweichende Branches oder fehlgeschlagene
nachgelagerte Abgleiche können einen Factory-Merge weder blockieren noch
zurückstufen. Änderungen einer persönlichen Kopie gelangen ausschließlich
durch ausdrückliches **Einreichen** in die Factory.

Die frühere Kopplung aus Schema 84 ist entfernt. Die Factory erzeugt keine
Intent-Abschlussaufträge für persönliche Checkouts mehr; neue Runner führen
diesen Ablauf auch gegenüber älteren Servern nicht mehr aus. Historische
Quittungen und Diagnosen bleiben erhalten, sind aber keine Abschlussbedingung.
Der lokale Tracking-Abgleich bleibt ein separater Vorgang.

Die Migration schließt vorhandene wartende Intents ausschließlich dann ab,
wenn ihre zugehörige Factory-Integration bereits einen gespeicherten
Ergebnis-Commit enthält. Alte Status-Aliase werden nicht mehr akzeptiert.
Der technische Kompatibilitätsname `target_main_confirmed` bezeichnet jetzt
den Abschluss im Factory-Stand, nicht eine lokale Checkout-Quittung.

Factory/API, Runner, Desktop-GUI und Android für diesen Ablauf gemeinsam
aktualisieren. Es wird kein zusätzlicher Runner, Worker oder Container
eingerichtet. Keine Testdatenbank und keine Datenbanksicherung beim Rollout
anlegen. Seit Schema 97 zeigt die Overview den bestätigten Factory-Abschluss
ohne Zeitlimit unter „Warten auf Abnahme“. Erst die Abnahme verschiebt den Intent
als „Abgeschlossen“ ins Archiv.

### Projekt-Merger in der Factory

Der Merger läuft als Aufgabe in `factoryd` und nutzt dieselbe bereits vorhandene
Factory-eigene OpenCode-Laufzeit. Er registriert keinen Runner, erstellt keinen
Gerätezugang und startet weder einen Worker-Prozess noch einen weiteren
Container. Das Server-Paket benötigt deshalb kein `factory-runner`-Binary.
Normale Runner werden weiterhin als unabhängige Pakete ausgeliefert.

Jedes Projekt behält seinen eigenen Arbeitsordner, seine Warteschlange und
einen wiederverwendbaren Merger-Tab. Das ist eine Trennung der Git-Arbeitsstände,
keine zusätzliche Container-Sicherheitsgrenze. Das Öffnen des Tabs bereitet nur
den Arbeitsordner vor; ohne Integration oder Nutzerprompt startet kein Modellturn.
Deterministische Git-Aufrufe werden relational mit Argumenten, Zeiten und
Exitstatus protokolliert und im Tab als „Toolbox · Factory-Git“ paginiert gezeigt.
Die Toolbox ist vom nativen Agent-Verlauf getrennt und erfindet keine alten Aufrufe.

Beim Rückbau früherer Sidecars bleiben deren Verzeichnisse und Volumes erhalten.
Den alten Container erst nach Prüfung des nativen Zustellstatus und des
Arbeitsordners stilllegen. Die einmalige Admin-Operation
`POST /v1/projects/{id}/merger/adopt-empty` akzeptiert ausschließlich eine frische
Operator-Bestätigung für eine leere native Session und einen sauberen Checkout
am ursprünglichen vorbereiteten Commit. Sie prüft zusätzlich den stillgelegten
Worker-Kontakt, die unveränderte Zuordnung und das leere Factory-Archiv.
Bei vorhandenem Verlauf, lokalen Änderungen oder unklarer Ausführung nicht
diesen Pfad verwenden. Stattdessen den Arbeitsstand gesondert übernehmen.
Alte Streams, Befehle und Dateien werden nicht gelöscht; die Übernahme erhält
einen typisierten Beleg. Anschließend den alten Runner über die normale,
gegen laufende Arbeit abgesicherte Runner-Verwaltung entfernen und seinen
Zugang widerrufen.

Die Ressourcenfreigabe des alten Sidecars wird nicht zusätzlich reserviert:
Factory 1024 MiB, PostgreSQL 512 MiB und normaler Runner 1024 MiB ergeben
weiterhin insgesamt 2560 MiB. Alte Merger-Datenverzeichnisse und Volumes
nicht entfernen. Vor dem Rollout den Review-Stand in `main` integrieren und
einen normalen Release-Tag verwenden; keine vorhandenen Tags verschieben.
Vor der Übernahme native Nachrichten, Inbox und aktive Turns erneut prüfen,
sowie sauberen Git-Status und den exakten vorbereiteten HEAD belegen.
Erst nach erfolgreichem Rollout und tatsächlichem Integrationsfortschritt
die Stilllegung abschließen. Keine Datenbanksicherung beim Rollout anlegen.

Server, normale Runner und GUIs gemeinsam aktualisieren.
Die neue GUI verlangt `project-sync-targets-v1` und `factory-owned-merger-v1`;
sie fällt nicht auf die alte
Runner-gebundene Spiegelverwaltung zurück. Schema 83 ergänzt ausschließlich
typisierte Tabellen und Spalten; vorhandene Einreichungen, Worktrees und
alte Spiegelzuordnungen bleiben erhalten. Die GUI übernimmt nur Zuordnungen
ihres bekannten lokalen Runners, niemals Pfade entfernter Runner.

Unter **Releases → Neues Release** einen Linux-Runner mit lokalem, sauberem
`main` und mindestens ein Ziel auswählen. Alle drei Ziele sind standardmäßig
ausgeschaltet und frei kombinierbar. Der Versionscommit und die zum gewählten
Ziel passende Release-Prüfung erfolgen vor dem Tag. Der Runner braucht Cargo und
Python ≥ 3.11. Android-Build, Android-SDK und
[Signierung](android.md#stabile-release-signierung) werden ausschließlich bei
gewähltem Play-Ziel benötigt, nicht für Server- oder Runner-Deployments.

- **Deploy factory and runner on rs9tm** baut und überträgt die geprüften
  Server- und Runner-Pakete und plant `ansible-playbook -i inventory.ini
  playbook.yml -t yoloforge` in `/opt/install/ansible` ein. SSH und SCP verwenden
  ausschließlich `SSH_RS9TM_HOST`, `SSH_RS9TM_USER`, `SSH_RS9TM_PORT` und
  `SSH_RS9TM_KEY` aus Factory. Der Runner braucht Docker und einen vertrauenswürdig
  hinterlegten Hostschlüssel in `known_hosts`; lokale SSH-Identitäten, Agent und
  Host-Aliasse werden nicht verwendet.
- **Deploy runner local** baut den optimierten Runner aus dem Release-Commit,
  ersetzt das Binary atomar und startet den ausführenden Linux-Runner neu.
  Unterstützt werden die systemd-Benutzer-Unit aus `deploy/factory-runner@.service`
  und direkt gestartete Runner mit beschreibbarem Binary-Verzeichnis und
  Linux-PID-FDs. Es wird kein anderer Runner ausgewählt oder neu gestartet.
  Direkt gestartete Runner werden auch nach atomarem Ersetzen ihres Binarys
  erkannt: Der Linux-Zusatz ` (deleted)` wird nur bei nachweislich entlinktem
  Executable entfernt. Die Elternprozess- und Release-Runner-ID-Prüfung bleibt
  zwingend; `--id WERT` und `--id=WERT` sind gleichwertig. Symlink-Ziele und
  mehrdeutige oder abweichende IDs werden abgelehnt.
- **Deploy android app to google play** lädt ausschließlich das signierte AAB
  für `com.trigonmedia.yoloforge` in den Track `internal` (Status `completed`).
  Der Publisher verwendet die Service-Account-JSON aus `ANDROID_PLAY_PUBLISHING`.
  Vor dem Versionscommit/Tag richtet das Skript eine temporäre Python-venv mit
  festgelegten Versionen von `google-auth` und `requests` ein; der Runner benötigt
  Python-venv/ensurepip und Zugriff auf den Python-Paketindex, aber kein Fastlane
  oder Ruby. Die Umgebung wird auch bei Fehlern entfernt; ohne Play-Ziel wird
  sie nicht angelegt. Store-Metadaten bleiben unverändert. Dieses Secret ersetzt
  nicht den bestehenden Android-Signaturschlüssel.

Die im Manifest deklarierten Eingaben müssen wie bisher dem Workflow `release`
für YoloForge freigegeben sein. Das Manifest enthält keine neue, von älteren
Factory-Versionen oder Runnern abgelehnte Felder. Diese
drei Optionen pushen nichts zu GitHub.

Auf `rs9tm` muss der SSH-Benutzer den Timer mit `sudo -n systemd-run` einplanen
können. Ansible läuft mit der UID und GID des SSH-Benutzers. Sobald systemd
die Übergabe bestätigt, endet das Skript erfolgreich. Ansible startet nach
30 Sekunden, damit der Runner das Ergebnis vor dem Factory-Neustart melden
kann. Das lokale Update startet ebenfalls erst nach 30 Sekunden. Ein
erfolgreicher Factory-Release-Status bedeutet für diese beiden Ziele
**Rollout eingeplant**, nicht **Rollout abgeschlossen**. Den tatsächlichen Rollout
auf `rs9tm` im Journal prüfen:
`journalctl -u yoloforge-release-vX.Y.Z.service`.

Bei einem Fehler nach dem Tag den Blocker beheben und dasselbe Release mit dem
angebotenen Feld für den vorhandenen Tag erneut starten. Der Tag muss in Factory
main enthalten sein; neuere Main-Commits verändern das wiederholte Release nicht.
Auf einem anderen Runner wird der unveränderte Tag-Commit neu geprüft, statt eine
lokale Prüfdatei des ursprünglichen Runners vorauszusetzen.
Nach einer unterbrochenen Übergabe oder einem Ansible-Fehler zuerst Timer und
Journal auf `rs9tm` prüfen, bevor derselbe Tag erneut eingeplant wird.
Bei einem Teilfehler nur die noch offenen Ziele auswählen und vor einem Retry
bei Google Play prüfen, ob der interne Track den VersionCode bereits enthält.

## Lokaler Rollout durch den Betreiber

Vor jedem neuen Release-Tag muss `python3 scripts/release-check.py` für den
exakten finalen Commit erfolgreich sein. Das Gate exportiert diesen Commit
isoliert und führt standardmäßig die Preflight-Gruppen `source`, `native` und
`android` sowie die optimierten Builds für Server, Runner und Desktop aus.
Der Factory-Workflow wählt für reine Server-/Runner-Ziele nur `source` und
`native`; die Prüfquittung enthält ihre Scopes. Eine solche Quittung erlaubt
keinen späteren Android-Rollout ohne dessen zusätzliche Prüfung.
Das kurze Zeitlimit der Factory-Integration gilt hier nicht. GitHub prüft
zusätzlich die plattformspezifischen Builds und Release-Pakete.
Der Beleg ist an die Commit-ID gebunden; jede Änderung erfordert einen neuen
Lauf. `deploy-local-main.sh` regeneriert nach dem Versionswechsel die
API-Dokumentation, führt das Gate vor dem Tag aus und verlangt auch bei
`--resume` den passenden erfolgreichen Beleg.

Für einen direkten Rollout ohne GitHub gibt es `scripts/deploy-local-main.sh`.
Es arbeitet nur auf einem ausgecheckten lokalen `main` ohne uncommittete
Änderungen am Release-Quellstand. Die beiden Deployment-Scripte und diese
Anleitung dürfen uncommittet sein und werden nicht mitcommittet. Es erhöht die
Patch-Version oberhalb der Workspace-Version und vorhandener lokaler Release-Tags
sowie zuvor abgerufener GitHub-Release-Tags. Die GitHub-Vorbereitung hält diese
separat unter `refs/remotes/github-release/tags/` aktuell; abweichende historische
Tag-Objekte überschreiben keine lokalen Tags und blockieren keine neue Versionswahl.
Das Skript committet `Cargo.toml` und `Cargo.lock` und legt einen annotierten Tag an. Es
pusht nichts. Anschließend baut es Server und Runner exakt aus dem Tag, lädt
beide Pakete nach `/opt/localbox/yoloforgeincoming` auf `rs9tm` und prüft dort die
SHA-256-Summen, bevor es Ansible anstößt.

```sh
scripts/deploy-local-main.sh --dry-run
scripts/deploy-local-main.sh
# Bei Fehler nach dem Tag: denselben Stand erneut bauen und übergeben
scripts/deploy-local-main.sh --resume v0.1.40
```

Nach dem Upload führt das Script auf `rs9tm` aus:

```sh
cd /opt/install/ansible
ansible-playbook -i inventory.ini playbook.yml -t yoloforge
```

Das Script übergibt keine Extra-Vars; die Paketauswahl bleibt Aufgabe des
Playbooks. Benötigt werden Docker lokal, SSH ohne Passwortabfrage und die
bestehenden `sudo -n`-Rechte für das Upload-Staging. `--dry-run` greift weder
auf den Server zu noch verändert es Git.

## Gemeinsames Ressourcenbudget auf rs9tm

Factory-Container, PostgreSQL-Container und nativer Runner gehören auf dem
geteilten Host gemeinsam zur systemd-Gruppe `yoloforge.slice`. Ein Limit allein
am Runner schützt nicht vor dem Gesamtverbrauch von API, Datenbank und Builds.
Die Betreiber-Ansible-Rolle unter `/opt/install/ansible/roles/yoloforge` setzt
`cgroup_parent: yoloforge.slice` für beide Container und `Slice=yoloforge.slice`
für den Runner. Nach einer Änderung der Container-Zuordnung müssen die Container
neu erstellt werden; ein bloßer Prozessneustart verschiebt ihre cgroup nicht.

Das konfigurierte Budget beträgt zusammen **5120 MiB**, mit `MemoryHigh=4608M`
und höchstens zwei CPU-Kernen. Die Einzelgrenzen sind 3072 MiB für die Factory,
2048 MiB für PostgreSQL und 3584 MiB für den Runner (`MemoryHigh=3072M`).
Die Spitzenbudgets der Kinder überlappen; die gemeinsame cgroup begrenzt
weiterhin den tatsächlichen Gesamtverbrauch. Der Runner bekommt höchstens
einen CPU-Kern, `CARGO_BUILD_JOBS=1`, niedrigere Priorität und keine Debugsymbole
für Entwicklungs-/Test-Builds. Ein Build, dessen einzelner Compiler-Prozess nicht
ins Budget passt, kann scheitern; das Budget garantiert keine erfolgreiche
Kompilierung beliebig großer Projekte. `OOMPolicy=kill` beendet bei einem
Runner-OOM den ganzen zugehörigen Prozessbaum; das Startlimit verhindert eine
unbegrenzte schnelle Neustartschleife.

Die gemeinsame Gruppe begrenzt Lese-/Schreib-I/O auf je 20 MB/s und 1000 IOPS,
sowohl für das verschlüsselte Loop-Gerät hinter `/opt/localbox` als auch für
die Root-Platte. `TMPDIR` des Runners liegt unter dessen privatem `tmp`-Ordner.
Die Factory verwendet vier Datenbankverbindungen und begrenzte glibc-Arenen.
Die Einstellungen stehen in `group_vars/yoloforge.yml`, `tasks/resources.yml`
und den Compose-/systemd-Templates der Betreiber-Rolle; ein Git-Push ist dafür
nicht erforderlich. Änderungen an fremden Diensten sind nicht Teil dieses
Budgets, und deren Wachstum kann weiterhin den Host belasten.

Nach jedem Rollout prüft die Betreiber-Rolle das tatsächliche Docker-Limit und
gleicht Abweichungen mit `docker update` ohne weiteren Factory-Neustart ab.
Ein `daemon-reload` allein genügt bei einer bereits aktiven Slice nicht:
`systemctl set-property --runtime` setzt zusätzlich deren aktive Speichergrenzen;
das gerenderte Unit-File hält dieselben Werte für den nächsten Systemstart fest.

### Speicherprofil vom 19.12.2026

Ein 124-Sekunden-Heaptrack-Profil von Factory v0.2.102 unter produktiver Last
ergab 549 MB maximalen Heap, davon rund 481 MB in HTTP-Empfangspuffern.
Checkpoint-Uploads enthielten ungefähr 30 MB pro Body. Zusätzlich erzeugte die
bisherige Byte-für-Byte-Hex-Konvertierung Millionen kurzlebiger Allokationen.
Diese Messung ist eine Ausgangsmessung, kein Vergleich der optimierten Version.

Die Aufnahme liegt auf rs9tm unter
`/tmp/opencode/factory-memory-20261219/heaptrack.factoryd.gz`, Rohdaten und
`summary.txt` daneben. Das Profil enthält Allocation-Größen und Aufrufstapel,
keine Inhalte der Allokationen. Die Factory läuft wieder ohne Profiler.
Für weitere Aufnahmen den Profiler nur auf den Factory-Prozess anwenden,
nicht als globale Container-Umgebung auf Init, Healthchecks oder Unterprozesse.
Bei einem Compose-Entrypoint-Override müssen die ursprünglichen Image-Argumente
explizit als `command` erhalten bleiben, insbesondere der Datenbankpfad.

Große Bundle-Uploads besitzen nun vor dem Body-Einlesen ein gemeinsames
Admission-Budget. Ein beschäftigter Upload-Pfad antwortet mit HTTP 503 und
`Retry-After`, ohne einen weiteren vollständigen Body zu sammeln. Der
Datenbankworker behält das Budget auch bei einem Client-Abbruch bis zum Ende.
Empfangene Chunks werden direkt in einen begrenzten Puffer kopiert und danach
freigegeben; eine Liste geteilter HTTP-Frames darf deren größere
Empfangsallokationen nicht bis zum Upload-Ende festhalten. Nur ein Stillstand
von 30 Sekunden beendet einen Upload, nicht dessen gesamte Übertragungsdauer.

Schema 145 speichert historische Bild-/Datei-Wire-Bytes einmal mit Fremdschlüsseln.
Bestehende Historie wird nach dem Start automatisch einzeln im Hintergrund
normalisiert; es gibt keinen mehrgigabytegroßen Rewrite beim API-Start.
Originale bleiben bis zur jeweiligen atomaren Umstellung lesbar.
Bei expliziter Löschung entfernt die Datenbank auch die letzte nicht mehr
referenzierte gemeinsame Kopie. Ein Zurückrollen auf eine ältere Factory-Version
nach dieser Schemamigration ist nicht unterstützt.

`MemoryHigh` des Runners muss neben dem Steuerprozess und OpenCode auch den
Arbeitsbedarf der gestarteten Werkzeuge berücksichtigen. Ein dauerhaft zu
niedriger Wert kann stundenlange Speicher-Rückgewinnung und I/O-Wartezeiten
verursachen, obwohl noch kein OOM ausgelöst wurde. Bei einem scheinbar stehenden
Runner deshalb dessen `memory.events`, `memory.pressure` und `io.pressure` in
der systemd-cgroup prüfen; nicht allein auf Prozessexistenz oder Heartbeats
vertrauen. Das gemeinsame Host-Budget bleibt dabei verbindlich.

Der verwaltete OpenCode-Prozess übernimmt jetzt ausdrücklich
`CARGO_BUILD_JOBS` und `GRADLE_OPTS` aus dem Runner-Dienst. Andere
Umgebungsvariablen oder Factory-Zugangsschlüssel werden dadurch nicht
weitergereicht. Für Android-Builds in einem kleinen Runner-Budget kann der
Betreiber beispielsweise
`GRADLE_OPTS="-Dorg.gradle.jvmargs=-Xmx512m -Dorg.gradle.workers.max=1"`
im Runner-Dienst konfigurieren. Ein Projekt kann für seine Tests trotzdem mehr
Speicher benötigen; dann den konkreten Build auf einem ausreichend ausgestatteten
Runner ausführen, statt das gemeinsame Host-Limit zu entfernen.

## Automatische Merger-Zustellung und sichtbare Integrationsblockaden

Eine fehlende HTTP-Bestätigung hält einen Merger nicht mehr bis zu einem
manuellen Retry an. Die Factory liest die konkrete Nachricht, die native Inbox
und den aktiven Ausführungszustand. Nur wenn die Nachricht in beiden Projektionen
fehlt, noch keine Annahme bestätigt wurde und die Session inaktiv ist, stellt sie
dieselbe Nachrichten-ID automatisch erneut zu. Fehlgeschlagene Lesezugriffe,
abweichende Inhalte, aktive Turns und bereits angenommene Nachrichten erlauben
keinen Doppelstart. Für nachgereichte Nachrichten gilt derselbe Abgleich.

Ein technischer Merger-Blocker aktualisiert den zugehörigen Intent. Desktop und
Android zeigen den Retry-Status und den Grund direkt am Intent. Die automatische
Zustellung erfordert das Factory-Update, die Weitergabe der Build-Limits das
Runner-Update.

Die API baut vollständige und Desktop-Snapshots nur einzeln auf, einschließlich
JSON-Serialisierung außerhalb der asynchronen HTTP-Worker. Nach zwei Sekunden
Wartezeit wird zusätzliche Last mit HTTP 503 und `Retry-After: 2` abgewiesen.
Client-Abbrüche geben das Budget erst nach Ende der tatsächlich laufenden
Arbeit frei. Desktop-Snapshots entfernen Anhangsbytes bereits in der SQL-Projektion;
Originaldaten und Lazy-Loading-Endpunkte bleiben unverändert. Health und Presence
werden nicht vom Snapshot-Limit blockiert.

`yoloforge` ist der neue CLI-Einstieg; die folgenden `factory`-Befehle verwenden
den kompatiblen Alias. Bestehende Datenpfade, Dienstnamen und Protokollkennungen
bleiben kompatibel. Ab v0.1.1 sind die Komponenten getrennt:

| Release-Asset | Inhalt |
| --- | --- |
| `yoloforge-server-vVERSION-linux-ARCH.tar.gz` | Server-Binary, Dockerfile für dieses Binary, Compose, Backup-Werkzeug, Betriebsdokumentation |
| `yoloforge-gui-vVERSION-linux-ARCH.tar.gz` | Linux-GUI mit Server, Runner und OpenCode |
| `yoloforge-gui-vVERSION-macos-aarch64.tar.gz` | macOS-App mit Server, Runner und OpenCode (Apple Silicon) |
| `yoloforge-gui-vVERSION-windows-x86_64.zip` | Windows-GUI mit Server, Runner und OpenCode |
| `yoloforge-runner-vVERSION-linux-ARCH.tar.gz` | Separater Linux-Runner und Dienstvorlagen |
| `yoloforge-runner-vVERSION-macos-aarch64.tar.gz` | Separater macOS-Runner (Apple Silicon) |
| `yoloforge-runner-vVERSION-windows-x86_64.zip` | Separater Windows-Runner |
| `*.sha256` | Prüfsumme des jeweiligen Archivs |
| `SHA256SUMS` | Gemeinsame Prüfsummenliste aller zehn Pakete |

Ansible lädt das passende **Server-Paket** aus dem neuesten vollständigen Release,
prüft dessen `.sha256`, entpackt es versioniert und führt im Paketverzeichnis
`docker compose -p yoloforge up -d --build` aus. `YOLOFORGE_VERSION` ist der geladene
Tag; `FACTORY_BOOTSTRAP_FILE` verweist auf die private Bootstrap-Datei. Das enthaltene
Dockerfile kopiert das fertige Binary ins Image: Auf dem Zielserver werden weder
Rust noch ein Source-Checkout benötigt. Compose-Projektname und Datenvolume müssen
bei Updates stabil bleiben. Das Paket funktioniert auch ohne Zugriff auf GHCR.

Die folgende Quellbaum-Compose-Datei `deploy/compose.yaml` ist die alternative
Variante für vorgebaute Images; im Release-Paket liegt die Binary-basierte
Compose-Datei direkt neben dem Server-Binary.

Implementiert: Factory-Container, Healthcheck, Geräte-/Runner-Credentials,
SSE-Replay, Runner-Long-Poll, systemd-Vorlage, SSH-Launcher und SQLite-Backup/Restore.
Abgenommen: lokales Ubuntu-24.04-Containerimage auf x86_64, echter Containerneustart,
Geräteschlüssel/Widerruf und Live-WAL-Sicherung. Ein separater Zielserver,
systemd-Autostart am Laptop, ARM-Binaries und veröffentlichte GitHub-Releases
sind noch nicht abgenommen. Gesamtstand: [implementation-status.md](implementation-status.md).

## Versionierter Installationsvertrag für Ansible

Der Betreiber verwaltet Host, SSH, Docker, Benutzer und Installation weiterhin
mit seinem eigenen Ansible. Factory benötigt keinen Docker-Socket.

| Einstellung | Vertrag |
| --- | --- |
| `FACTORY_IMAGE` | konkreter GHCR-Tag plus Digest; lokal `yoloforge-server:development` |
| `FACTORY_PORT` | Host-Loopback-Port, Standard 7432 |
| `FACTORY_BOOTSTRAP_FILE` | absoluter Hostpfad, lesbar durch Container-UID/GID 10001, z.B. Eigentümer 10001 und Modus 0400 |
| `YOLOFORGE_TRUSTED_CLIENT_PROXY` | optional: einzelne Quell-IP des vertrauenswürdigen HTTPS-Reverse-Proxys, wie `factoryd` sie als TCP-Gegenstelle sieht |
| Daten | Compose-Volume `factory-data`, im Container `/data`, UID/GID 10001, Verzeichnis 0700 |
| Readiness | `GET /healthz`, 200 nach Initialisierung/Migration und erfolgreichem DB-Lesezugriff |
| Shutdown | SIGTERM; SSE und Long-Polls werden beendet; laufende OpenCode-Agenten bleiben unabhängig |
| Kompatibilität | Factory-Protokoll 1, DB-Schema 48, OpenCode 2.0.27 |

Bootstrap-Datei mit mindestens 32 zufälligen druckbaren ASCII-Zeichen erzeugen,
z.B. mittels Ansible `password`-Lookup oder `secrets.token_hex(32)`. Keine Secrets
in Git, Image-Buildargs oder Kommandozeilenargumenten ablegen.

```sh
docker build -f deploy/Dockerfile -t yoloforge-server:development .
export FACTORY_IMAGE=yoloforge-server:development
export FACTORY_BOOTSTRAP_FILE=/ABSOLUTER/PRIVATER/PFAD/bootstrap.token
docker compose -p yoloforge -f deploy/compose.yaml up -d
curl --fail http://127.0.0.1:7432/healthz
```

Das Image läuft als UID 10001, mit schreibgeschütztem Root-Dateisystem und
beschreibbarem Datenvolume. Nur der Container bindet `0.0.0.0`; Compose veröffentlicht
den Port ausschließlich auf `127.0.0.1`. Außerhalb des Containers bleibt die
Loopback-Bindung Standard; eine andere Bindung verlangt ausdrücklich
`--allow-container-network`. TLS am Factory-Prozess ist nicht implementiert;
Remotezugriff läuft über einen SSH-Tunnel oder einen HTTPS-Reverse-Proxy.

### Öffentliche Client-IP im Overview

GUI-Clients und lokale Runner zeigen die öffentliche Quell-IP der Verbindung.
Direktverbindungen verwenden die vom Server beobachtete Adresse. Hinter einem
HTTPS-Reverse-Proxy muss der Betreiber zwei Dinge konfigurieren:

1. Der Proxy **überschreibt** `X-Real-IP` mit der von ihm beobachteten Client-IP
   (z. B. bei einem direkt internetseitigen Nginx im Factory-`location`-Block:
   `proxy_set_header X-Real-IP $remote_addr;`). Er darf einen gleichnamigen
   eingehenden Header nicht weiterreichen.
2. `YOLOFORGE_TRUSTED_CLIENT_PROXY` in der Compose-Umgebung (z. B. in `.env`)
   auf die IP setzen, von der die Proxy-Verbindungen tatsächlich bei `factoryd`
   ankommen. Das ist nicht zwingend die öffentliche IP des Proxys. Nur eine
   Adresse vertrauen, von der ausschließlich der Proxy den Backend-Port erreicht:
   Eine gemeinsam genutzte Docker-Gateway- oder Loopback-Adresse ist ungeeignet,
   wenn auch andere Verbindungen unter derselben Adresse ankommen können.

Ohne feststellbare öffentliche IP (z. B. bei einem reinen SSH-Tunnel, einem
nicht konfigurierten Proxy oder einer LAN-Verbindung) steht dort „IP unbekannt“.
Server-Runner zeigen weiterhin die direkte Gegenstelle, auch wenn sie intern ist.

## Zugangsschlüssel und Rollen

`FACTORY_TOKEN_FILE` wird von Server, CLI und Runner unterstützt; alternativ
`FACTORY_TOKEN`. Beide gleichzeitig werden abgewiesen. Token-Dateien dürfen am
Ende einen Zeilenumbruch enthalten. Das Bootstrap-Token hat Adminrechte und ist
nicht für den normalen Client- oder Runnerbetrieb gedacht. Desktop und Android
melden sich mit Serveradresse und Zugangsschlüssel an. Bestehende Schlüssel
bleiben gültig. Einmalcodes und ihre Einlöse-Endpunkte entfallen.
Die Migration auf Schema 48 entfernt alte Einmalcodes; für einen Rollback
auf eine ältere Serverversion ist eine dazu passende Datenbanksicherung nötig.

Auf dem Server lässt sich mit der Bootstrap- oder einer Admin-Token-Datei ein
separater Operator-Schlüssel für Android ausstellen. Dafür ist keine CLI nötig:

```sh
TOKEN_DATEI=/privat/bootstrap.token
printf 'Authorization: Bearer %s\n' "$(cat "$TOKEN_DATEI")" |
  curl --silent --show-error --fail-with-body \
    --header @- --header 'X-Factory-Protocol: 1' \
    --header 'Content-Type: application/json' \
    --data '{"name":"Android","role":"operator"}' \
    http://127.0.0.1:7432/v1/devices
```

Der Wert `token` aus der Antwort ist der Zugangsschlüssel. Er wird bei der
Ausstellung einmal angezeigt und ist bis zum Widerruf gültig. Nicht in Logs,
geteilte Terminals oder unverschlüsselte Nachrichten kopieren.

Alternativ mit der eigenständigen CLI (`cargo build --locked -p factory-cli`):

```sh
# Adminzugang zum Server, direkt oder über den SSH-Tunnel:
export FACTORY_TOKEN_FILE=/privat/bootstrap.token
factory device create --role admin --name laptop-admin --output /privat/admin.token
export FACTORY_TOKEN_FILE=/privat/admin.token

factory device create --role operator --name Android --output /privat/android.token

# Den Runner vorher mit stabiler UUID benennen, dieselbe ID bei --id verwenden:
factory device create --role runner --runner RUNNER-UUID --name laptop-runner --output /privat/runner.token
factory device list
factory device revoke DEVICE-UUID
```

Die DB enthält ausschließlich SHA-256-Prüfwerte der Schlüssel; das Eventlog
enthält nur Geräte-Metadaten. Die CLI erstellt neue Ausgabedateien unter Unix
mit Modus 0600 und überschreibt keine vorhandenen Dateien. Bei einer
unterbrochenen Ausstellung den Geräteeintrag prüfen und gegebenenfalls
widerrufen, bevor ein neuer Schlüssel erstellt wird.

- **Admin:** Verwaltung und Geräteverwaltung.
- **Operator:** Projekte, Tickets, Streams, Fragen und Verlauf; keine Runner-Identität
  und keine Geräteverwaltung.
- **Runner:** ausschließlich Endpunkte seiner gebundenen Runner-ID; zusätzlich
  gelten Registrierung, Command-Zuordnung und Ownership-Epoche.

Widerruf sperrt neue Aufrufe und beendet offene SSE-/Long-Poll-Verbindungen.
Bereits laufende kurze Transaktionen können noch abschließen. Widerruf beendet
keine unabhängigen OpenCode-Prozesse und ist kein Ownership-Transfer.

Mit einem ausgestellten Admin-Geräteschlüssel kann der Server ohne Bootstrap-Umgebungsvariable
gestartet werden. Er verlangt dann mindestens einen aktiven Admin in der DB.
Für Compose den Bootstrap-Environment-/Secret-Eintrag aus der eigenen, von Ansible
verwalteten Konfiguration entfernen, Datenvolume und Compose-Projektname beibehalten.
Bei verlorenem letztem Adminzugang ist ein bewusst eingerichtetes neues
Bootstrap-Token mit Serverneustart der administrative Recovery-Weg.

## SSH und Runner als Dienst

OpenSSH-Hostalias und `known_hosts` werden vom Betreiber eingerichtet. Der Launcher
verwendet bestehende SSH-Konfiguration und Agent, `StrictHostKeyChecking=yes`,
`BatchMode=yes` und `ExitOnForwardFailure=yes`:

```sh
export FACTORY_TOKEN_FILE=/privat/operator.token
python3 scripts/factory-connect.py --host factory-server --local-port 17432 -- factory --snapshot
```

Für die Desktop-GUI am Hetzner-Server den Tunnel ausdrücklich als
Internetverbindung markieren:

```sh
python3 scripts/factory-connect.py --host rs9tm --via-internet -- yoloforge-gui
```

Die Overview zeigt dann bei aktiver Verbindung eine Weltkugel. Für SSH im LAN
`--via-internet` weglassen. Ohne Kennzeichnung sieht die GUI bei einem Tunnel
nur den lokalen Endpunkt und kann den weiteren Weg nicht erkennen.

Der Tunnel ist an den Clientprozess gebunden. Bei Tunnelende wird dieser beendet,
bei Clientende der Tunnel. Entfernte Agenten und deren Workspace-Ownership bleiben
unverändert. Der Launcher installiert keine Schlüssel und umgeht keine Hostprüfung.

`deploy/factory-runner@.service` nach `~/.config/systemd/user/` kopieren, Binaries
nach `~/.local/bin/` installieren und `runner.env.example` als private
`~/.config/yolofactory/runner-laptop.env` mit absoluten Pfaden ausfüllen.
Den tatsächlichen OpenCode-Service-Registrierungspfad aus der eigenen Installation
übernehmen; der Beispielpfad ist kein garantierter OpenCode-Standardpfad.

```sh
systemctl --user daemon-reload
systemctl --user enable --now factory-runner@laptop
systemctl --user status factory-runner@laptop
```

Ein dauerhafter Remote-Runner benötigt einen separat überwachten SSH-Tunnel,
etwa eine vom Betreiber verwaltete systemd-Unit. Bei geschlossenem Laptop kann
der lokale Runner nicht weiterarbeiten. Server-Runner und OpenCode müssen dieselben
absoluten Worktree-Pfade sehen. Journals nicht zwischen Runner-IDs austauschen.

## Backup, Restore und Updates

`scripts/factory-backup.py` verwendet die SQLite-Online-Backup-API einschließlich
WAL, prüft Integrität und Foreign Keys und erstellt ein neues privates Ziel.
Ausgabe: Schema-Version, SHA-256 und Größe. Ein bestehendes Ziel oder vorhandene
WAL-/SHM-Sidecars werden niemals überschrieben.

```sh
python3 scripts/factory-backup.py backup --source /daten/factory.sqlite3 --destination /backup/factory-2026-11-21.sqlite3
python3 scripts/factory-backup.py restore --source /backup/factory-2026-11-21.sqlite3 --destination /neue-daten/factory.sqlite3
```

Im Container ist das Skript als `factory-backup` installiert. Sicherungen aus dem
Volume auf einen getrennten, zugriffsgeschützten Sicherungsort kopieren.
Das Skript sichert **nur die Factory-DB**. Runner-Journals, Repositories samt
Worktrees, OpenCode-Zustand und Credential-Dateien separat konsistent sichern.
Ein DB-Restore ist keine Prozessrücksetzung: während einer Gesamtwiederherstellung
Runner und OpenCode kontrolliert anhalten; unbestätigt laufende Prozesse nicht
durch einen zweiten Schreiber ersetzen.

Updateablauf für Ansible:

1. Version/Digest und Prüfsummen festlegen, aktuellen Zustand sichern.
2. Dienste koordiniert aktualisieren; aktive Agenten und Journals beibehalten.
3. Factory starten, Migration/Healthcheck abwarten, Runner/TUIs aktualisieren.
4. Snapshot, Registrierungen und eine ungefährliche Leseoperation prüfen.

Downgrade auf ein älteres DB-Schema wird abgewiesen. Rollback benötigt die passende
Sicherung plus vorheriges Binary/Image. Restore immer in einen neuen Pfad bzw.
ein neues Volume; erst danach die gestoppte Dienstkonfiguration umschalten.

## Releases und Prüfungen

Release-Workflows und geprüfte Installationswege sind unter [CI](ci.md) beschrieben.

`server-image.json` enthält den unveränderlichen GHCR-Digest. Ansible löst
`https://api.github.com/repos/farion/yoloforge/releases/latest` einmal pro Lauf
auf, lädt die Server-Assets dieses Tags und prüft die passende Prüfsumme.
Alternativ kann es den Image-Digest verwenden. So werden während eines Builds keine halbfertigen Releases
als neuestes Release installiert.

Lokale Abnahme:

```sh
cargo build --workspace --locked
cargo test --workspace --locked
python3 -u scripts/smoke-foundation.py
python3 -u scripts/smoke-backup.py
python3 -u scripts/smoke-deployment.py --image yoloforge-server:development
```

Der Container-Smoke erzeugt ausschließlich eigene temporäre Container/Volumes
und entfernt diese anschließend; das authentifizierte OpenCode-Labor bleibt erhalten.
