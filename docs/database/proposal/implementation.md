# Umsetzungsstand

> Historische Prüfprotokolle: Die unten erwähnten PostgreSQL-Testläufe und
> `with-test-postgres.py` gehören zum früheren Prüfplan. Der Launcher wurde
> entfernt. Aktuell laufen lokal und in GitHub ausschließlich die gemeinsamen
> datenbankfreien Prüfungen aus `scripts/preflight.py`; siehe [CI](../../ci.md).

## Lokaler Startfix: Runner-Journal 20

Ein lokales Journal 11 enthielt das historische Feld
`agent.idle_result_fingerprint`. Die rein lesende, seitenweise Prüfung aller
1.581 lokalen Records ergab 1.478 fehlende Felder, 102 explizite Nullwerte und
einen 64-stelligen Hex-Digest. Der ursprüngliche Wert wurde nicht ausgegeben.

Journal 20 bewahrt Absent/Null/Digest getrennt durch einen Präsenzmarker und
einen typisierten TEXT-Digest samt 64-ASCII-Hex-CHECK. Groß-/Kleinschreibung
bleibt erhalten; Formen außerhalb dieses belegten Vertrags blockieren atomar.
Ein vorhandenes Journal 19 erhält ausschließlich die beiden neuen Spalten,
Default 0/NULL und die neue Versionsnummer. Ältere Journals konvertieren in
derselben Transaktion direkt bis 20. Die ursprünglichen Journal19-DDLs wurden
nicht rückwirkend verändert.

Geprüft sind v1/v11→20, v19→20, exakte Serialisierung, Datei-Reopen,
Unveränderlichkeit und Rollback ungültiger Formen. Die tatsächliche Migration
des Benutzerjournals erfolgt erst beim nächsten ausdrücklich ausgelösten
Runner-Start. Weder Benutzer-GUI noch zuvor gestoppte Dienste wurden für Tests
gestartet. Der unten dokumentierte rs9tm-Rollout bleibt auf Journal 19;
Journal 20 wurde nicht ungefragt auf rs9tm ausgerollt.

## Integrierter Stand: Factory 78 / Runner 19

Die Versionskette ist implementiert. Die aktuellen physischen Inventare enthalten
keine `*_nodes`-Tabellen. Factory umfasst 408 Tabellen/652 Fremdschlüssel,
Runner 106 Tabellen/104 Fremdschlüssel. Die hohe Tabellenzahl folgt den festen
fachlichen Varianten, nicht einem generischen Objektbaum.

Schema 78 ersetzt Event-/Request-Bäume durch 73 geschlossene Varianten mit
193 Relationen. Historische Headerwerte sind über 24 explizite Quellen
referenzierbar; CHECKs schließen eine gleichzeitige Wertkopie aus,
Integritäts-Trigger verhindern fehlende oder veränderte Quellen. Sie
synchronisieren keine Projektionen. Replay bleibt unabhängig vom aktuellen
Entitätsstand. `archive.file` verwendet den `ArchiveBlob`-Vertrag; historische
Reviewer-Freigaben haben einen eigenen Adapter.

Journal 19 trennt empfangene unveränderliche Eingaben, gepinnte Workspace-Specs,
Ausführungszustand, lokale Ergebnisse, Fragenquittungen und Archiv-Outbox.
Workspace-/Git-Ausführungen referenzieren denselben Spec. Der Quellinventartest
führt sämtliche Journal-DDLs zusätzlich in SQLite `:memory:` aus und vergleicht
alle Tabellen, Spalten und Fremdschlüssel mit dem dokumentierten Modell.

**Originaltreue:** Negative Null wird in SQLite durch explizite typisierte
Marker samt CHECK erhalten, einschließlich des temporären v1-Upgrades.
Reopen-Tests prüfen Bits, Vorzeichen und Serialisierung. Migrations- und
Unveränderlichkeitsprüfungen unterscheiden `-0.0` von `+0.0`; gewöhnliche
`serde_json::Value`-Gleichheit reicht dafür nicht. Bereits ohne Original
historisch verlorene Vorzeichen können nicht rekonstruiert werden.

**Bestätigte integrierte Nachweise:** Runner auf dem
Provider-/Metadatenstand vollständig 190 bestanden,
3 umgebungsabhängig ignoriert, 0 gefiltert; Factory-Bibliothek 198 bestanden,
1 ignoriert (vor den letzten zusätzlichen Event-Regressionen). Event/Replay
11 gezielte Tests, Purge 3 und Tasks 3 nach den Integrationskorrekturen grün.
Factory-Fragen/Antworten 6 sowie Core-Frageverträge 3 grün.
Core vollständig 15 und Protocol 8 grün; Dokumentations-/Inventarprüfungen
23 grün. Die 17 weiteren Factory-Integrationssuites ergaben 97 bestanden,
4 Fehler und 1 ignoriert. Drei dieser Fehler sind gezielt nachgeprüft behoben:
Termination-Rollback (Testtrigger muss den historischen Header-UPDATE erfassen)
und zwei Workspace-Recovery-Fälle (historischer BYTEA-Leseweg).
Persistence vollständig 11 und Setup vollständig 2 sind nach Reparatur der
authentischen historischen Schema-Fixtures grün. Damit sind alle acht Fehler
des früheren Persistence-/Setup-/Tasks-/Purge-Laufs durch erfolgreiche Nachläufe
abgedeckt. Modellsettings vollständig 2/2 ebenfalls grün: Die Fixture liefert
jetzt den Intent-Titel und wählt die Workspace-Vorbereitung über die konkrete
Auftrags-ID. Dadurch kann ein lastabhängiger Titel-Backfill nicht mehr anstelle
der Vorbereitung ausgewählt werden; sämtliche Modellpinning-Prüfungen bleiben
erhalten. Somit sind auch alle vier Fehler der 17 weiteren Integrationssuites
durch erfolgreiche gezielte Nachläufe abgedeckt.
Beide Runner-`project_sync`-Integrationen sind zusätzlich gegen den letzten
Factory-Eventstand erneut grün.

Keine Commits, Merges oder GitHub-Releases. Test-Rollout auf rs9tm am
05.12.2026 erfolgreich; keine Datenbanksicherungen angelegt. Unbekannte native Varianten
bleiben atomare, diagnostizierte Migrationsblocker; die unten beschriebene
Provider-Vertragsgrenze bleibt bestehen.

## Factory-Schema 77: native Archive

### Test-Rollout und tatsächlicher Altbestand

Der erste rs9tm-Versuch brach an `content[].state.metadata.status` ab.
Die gesamte Schema-72→78-Transaktion wurde zurückgerollt; Schema 72 und
Originaldaten blieben erhalten. Der vorherige Server und Runner wurden
ohne Datenbank-Restore wieder bereitgestellt.

Anschließend wurde der Archivbestand vollständig in einem geordneten
Streaming-Durchlauf inventarisiert: 60.166 Nachrichten, 2.018.233 Knoten,
höchstens 627 Knoten pro Nachricht. Ausgegeben wurden ausschließlich
strukturelle Pfade, Typen, Tool-Namen und Zähler, keine Tool-Inhalte oder
verschlüsselten Reasoning-Werte. Die belegten zusätzlichen Tool-Metadaten
haben feste relationale Adapter; Core, Factory und Runner sind synchron.
25 gezielte Core-/Migrations-/Reopen-Tests bestanden. Die vollständige
read-only Vorprüfung konkreter Werte fand zunächst 281 interne
`factory_publication`-Nachrichten und elf ältere Discussion-Transportformen.
Beide erhielten explizite Adapter. Der abschließende Durchlauf prüfte
122.745 Datensätze in 7.674 Seiten mit höchstens 16 Einträgen: keine Befunde.

**Abgeschlossen:** Factory-Schema 78 und Runner-Journal 19 sind auf rs9tm
gespeichert; Server healthy, Runner active mit null Neustarts, OpenCode ready.
Serverimage: `local/yoloforge-server:0.2.21-x86_64-863d525b43eb`.
Der Compose-Startup-Healthcheck war für die Migration zu kurz; der Abschluss
wartete ausdrücklich auf HTTP-Bereitschaft, nicht nur den Docker-Proxy-Port.

Der Code-Nachrollout korrigierte die Quittungserkennung von
`ManualPromptReceipt`, den ausschließlich auf Root-Nachrichten anzuwendenden
Archiv-ID-Guard und die auf 20 Sekunden begrenzte OpenCode-Versionsprobe mit
Prozessabbruch bei Timeout. Gezielte Nachläufe: zwei Quittungs-/API-Replay-Tests,
zehn Runner-Archivtests einschließlich Child-IDs und Root-Konflikten sowie ein
Versionprobe-Test grün. Die vorherige Runner-Vollsuite ist davon getrennt zu
bewerten, nicht als nach diesen letzten Änderungen erneut ausgeführt auszugeben.

Remote-Smoke grün: Health 200, ohne Credential 401, alter Vollsnapshot 410,
neue indizierte Desktopansicht dreimal 17.298 Byte, warm 55,5/54,3 ms,
Runner online/OpenCode ready, historisches Ereignis 200. Die normalen Antworten
bleiben unter 200.000 Byte. Lokaler Workspace und signierte Android-APK/AAB sind
gebaut. Log: `/tmp/opencode/rs9tm-runtime-fix-smoke.log`.

Der native Archivadapter nutzt feste, gemeinsam generierte Spalten/Relationen
für Factory und Runner. Originalstrings, Zahlenrepräsentationen, optionale
Null-/Leerformen, geordnete Content-/Dateireferenzen und Streaming-Strings
bleiben erhalten. Die ursprüngliche Nachricht-ID wird aus dem Owner gelesen;
ein Präsenzmarker unterscheidet historische Nachrichten ohne native ID.
`archive_message_nodes` und unabhängig beschreibbare Header-Projektionen
werden erst nach geprüftem Roundtrip innerhalb der Migration entfernt.

Die internen Tools `factory_handoff` (leerer Input) und `factory_save_intent`
(`title`, `prompt`, `enqueue`) haben konkrete typisierte Adapter und
Pflichtfeldprüfungen. Ihr Streaming-/Running-/Completed-Roundtrip ist geprüft.
Der Generator `scripts/generate-native-archive.py --check` prüft Core,
Factory-SQL und Runner-SQL gemeinsam ohne Dateien zu verändern.

Gezielt geprüft: Core 3 Tests, Factory native Archive 6 Tests,
Usage 2 Tests, zusätzlicher Plugin-Roundtrip 1 Test und Runner-Outbox
5 Tests. Archiv-Seitennachweis: 24.785 Byte, 2 SELECTs,
wiederholt 4,18–4,64 ms, Index Scan. Schema 78 ist inzwischen verdrahtet;
26 Archiv-Integrationstests und der anschließend korrigierte Blob-Test sind grün.

**Explizite Vertragsgrenze:** Die rs9tm-Bestandsprüfung belegt nun native
Textfelder `itemId`, `responseId`, `serviceTier`, `phase` und
`reasoningEncryptedContent`. Diese haben feste Adapter auf Nachrichten- und
Content-Ebene; Präsenz, Null, Leerstring und Originalbytes bleiben erhalten.
Die verschlüsselten Reasoning-Inhalte wurden für die Vertragsprüfung nicht
ausgegeben. Weitere unbekannte Felder und Formen blockieren mit
Command-/Message-ID und Adapterpfad atomar;
sie werden nicht verworfen oder als generische Payload gespeichert.
Das aggregierte Event-/Request-Feldinventar deckt 81 beobachtete Event-Arten
und 44 Request-Rootformen ab. Es beweist weder konkrete Enumwerte noch
konfliktfreie Identitäten; der vollständige Migrationslauf bleibt maßgeblich.

## Factory-Schema 76: aktuelle native Fragen

Form-Felder, Optionen, Bedingungen, Default-Auswahlen, historische
Frageoptionen, Permission-Ressourcen/Speichermuster sowie native Antwortzustände
stehen in elf festen fachlichen Relationen. Der Payload-Baum und seine dreizehn
Header-Projektionen entfallen. Listen und Filter lesen direkt diese Relationen.
Ein fester Batch pro Relation ersetzt die frühere Knotenrekonstruktion;
Schreibvorgänge verwenden mengenorientierte Inserts innerhalb der Transaktion.

Originalstrings einschließlich NUL/Unicode, Zahlenvarianten, optionale/leere
Sammlungen, Reihenfolge und doppelte Auswahlwerte bleiben erhalten. Nur die
SQL-Anzeigefunktion entfernt NUL für PostgreSQL-TEXT; die Originalbytes werden
weder gekürzt noch verändert. Der Adapter für abgewiesene
`factory_handoff.intent_id`-Versuche bewahrt den angeforderten Fremdbezug, damit
die bestehende Berechtigungsprüfung weiterhin ausdrücklich ablehnt.

Die Migration prüft seitenweise vollständige Gleichheit und benennt bei
unbekannten Varianten die Frage-ID und den fehlenden Adapter; der gesamte
Upgrade-Vorgang rollt dann zurück. Zusätzliche Tests prüfen Kind-Schreibfehler,
fehlend/leere Formen, native Zustände, exakte Zahlen und Strings, die Migration
selbst sowie den unveränderten Originalbestand nach einem Abbruch.

Nachweise: Library **182 bestanden / 1 ignoriert**; reparierte/erneut geprüfte
Integrationen Persistence **11**, Setup **2**, Tasks **40** bestanden.
Die weiteren ausgeführten Integrationen im vorherigen Gesamtlauf bestanden.
Schema-/Darstellungsprüfungen **20 bestanden**.
Die Gesamtmigration ist damit weiterhin **nicht abgeschlossen**.

Zusätzlicher Identitäts-/Lesenachweis: Native ID und Session-ID werden nicht
erneut gespeichert, sondern bei gesetztem Präsenzmarker aus der unveränderlichen
Frageidentität gelesen. Abweichende Originalidentitäten blockieren das Upgrade
mit Frage-ID. Drei gezielte Tests bestanden. Gegen 10.000 Fragen lädt eine
32er-Auswahl genau ihre Daten: **6.113 Byte**, **11 Query-Aufrufe und 11 explizite
Prepare-Aufrufe**, wiederholt **7,54–11,23 ms**. Der gemessene Join verwendet
`question_native_pkey` und `questions_pkey`, jeweils 32 Treffer, ohne Vollscan.
Diese Zahl misst Driver-Aufrufe, nicht Netzwerk-Roundtrips; große ausgewählte
Detailtexte sind davon weiterhin zu unterscheiden.

Nutzerfreigabe: MCP-Konfigurationen müssen im Zweifel nicht verlustfrei
übernommen werden, sondern dürfen neu eingerichtet werden. Das ist keine
Freigabe zum Verwerfen historischer Toolaufrufe, Resultate oder anderer Daten.

## Abgeschlossener erster Schritt: Runner-Schreibatomarität

### Ergänzung: Factory-Schema 75 – typisierte Antworten

`question_answer_nodes` ist durch typisierte Antwortwerte und geordnete
String-Auswahlen ersetzt. `answer_present` unterscheidet fehlende und leere
Antworten. Die unabhängig gespeicherten Projektionen `clarification_answer`
und `answer_decision` entfallen. Schlüssel und Texte werden als exakte
UTF-8-Skalare einschließlich NUL erhalten; numerische Werte verwenden
Bigint, Numeric beziehungsweise Double Precision.

Die Migration liest jeweils 32 Fragen, prüft den vollständigen Roundtrip
und entfernt die Altstruktur erst innerhalb derselben Transaktion.
Nicht unterstützte Antwortformen brechen mit Diagnose ab.
Regressionen prüfen Originalerhalt bei Migrationsabbruch, NUL/Unicode,
Integer-Grenzen, Auswahlreihenfolge und Duplikate, fehlend versus leer sowie
Rollback bei fehlgeschriebenen Auswahlzeilen.

Verifiziert: Factory-Library **180 bestanden, 1 ignoriert**, Persistence
**11 bestanden**, Questions **19 bestanden**; zusätzlich zwei zustandslose
Native-Question-Contract-Tests. Der neue Payload-Contract ist vorbereitet,
aber noch nicht an die Frage-Payload-Persistenz angeschlossen.

## Historischer Zwischenstand vor Factory 77/78 und Runner 19

Die folgenden Meilensteine dokumentieren die schrittweise Implementierung und
ihre damaligen Nachweise. Ihre offenen Arbeiten wurden durch die oben
beschriebenen Versionen abgelöst; `command_nodes` und die Event-/Request-Bäume
sind im aktuellen Schema entfernt.

Implementiert:

- `Journal::save` bestätigt Command-Header und sämtliche Detailänderungen
  gemeinsam in einer SQLite-Transaktion.
- `Journal::save_input_purge_receipt` bestätigt Manifest, verifizierte Roots und
  Abschlussstatus gemeinsam.
- Die beiden internen Mehranweisungs-Schreiber benötigen nun ausdrücklich eine
  `Transaction`, nicht lediglich eine beliebige `Connection`. Die vorhandene
  Migration verwendet ihre umgebende Transaktion.
- Ein Command-Save mit abweichender Stream-/Runner-/Epoch-/Kind-Identität wird
  abgewiesen, bevor neue Details unter dem unveränderten Header gespeichert werden.
- Eine Purge-Request-ID darf nicht mit einem anderen Ticket, Runner oder
  geänderten/geordneten Manifest wiederverwendet werden.

Die Identitätsprüfungen sind zunächst Schutz der bestehenden Schreibpfade.
Sie ersetzen nicht die noch ausstehenden Constraints des Zielschemas oder den
vollständigen Abgleich aller unveränderlichen Eingabefelder.

## Nachweise

Neue Regressionstests in
`crates/factory-runner/tests/unit/journal/atomicity_tests.rs`:

1. Fehler während des ersten Empfangs hinterlässt weder Header noch Teilrecord.
2. Fehler nach Headeränderung, Löschung und ersten Detail-Inserts erhält den
   vollständigen vorherigen Stand, auch nach erneutem Öffnen.
3. Fehler beim Ersetzen der Purge-Nachweise setzt Manifest und Abschlussstatus
   ebenfalls zurück; geänderte Request-Manifeste werden abgewiesen.
4. Ein Leser über eine zweite Verbindung sieht nur bestätigte Versionen.
5. Prozessende vor Commit, ausdrücklich ohne Rust-Destruktoren, erhält nach
   Neustart den alten Record und Header; SQLite-Integritätsprüfung besteht.
6. Geänderte Command-Identität erzeugt keine auseinanderlaufenden Header-/Detaildaten.

Ausgeführt:

```sh
TMPDIR=/tmp/opencode python3 scripts/with-test-postgres.py \
  --target x86_64-unknown-linux-gnu -- \
  cargo test -p factory-runner -- --test-threads=2
```

Ergebnis: **121 bestanden, 0 fehlgeschlagen, 3 standardmäßig ignoriert**.
Die ignorierten Tests benötigen Docker-Freezer-Images beziehungsweise eine
explizite OpenCode-Binärdatei. PostgreSQL wurde ausschließlich als eigener
temporärer Testcluster gestartet und anschließend beendet.

## Noch offene Vertragsgrenze vor vollständiger Ablösung der Objektbäume

Die Anwendung akzeptiert derzeit bewusst offene native Strukturen:

| Rust-Feld | Heutiger Vertrag |
| --- | --- |
| `ArchiveBatch.messages` | Liste beliebiger `serde_json::Value` |
| `ArchivedMessage.message` | Beliebiger nativer Nachrichteninhalt |
| `ExternalQuestion.payload` | Beliebige native Frage-/Formulardefinition |
| `Question.answer` | Optionale beliebige Antwortstruktur |

Der Runner hält insbesondere eine unbestätigte `ArchiveBatch` dauerhaft fest.
Eine verlustfreie Ablösung dieser Speicherung darf unbekannte native
Toolargumente, Ergebnisse oder Formularfelder nicht verwerfen.

Für den strikten bisherigen Zielvertrag sind versionierte Adapter mit
vollständigen konkreten Spalten/Beziehungen erforderlich. Ein unbekannter Vertrag
muss vor Speicherung bzw. Migration mit konkreter Diagnose abgewiesen werden.
Uneingeschränkte Aufnahme beliebiger zukünftiger Tool-/MCP-Strukturen ist damit
nicht gleichzeitig zugesichert.

**Nutzerentscheidung: strikt relational.** Die Alternative einer JSON-Ablage
nativer Originaldokumente ist verworfen. Unbekannte Varianten benötigen einen
vollständigen typisierten Adapter; ohne diesen muss die betroffene Speicherung
oder Migration blockieren. Es wurden weder neue JSON-Spalten noch Ersatz-BLOBs
oder generische Payload-Tabellen eingeführt.

## Zweiter Schritt: relationaler Runner-Checkpoint-Plan (Journal 13)

Implementiert in `journal/checkpoints.rs` und `journal/checkpoints.sql`:

- `checkpoint_operations`: Plan, Workspace, konkret gepinnter Kontext und
  optionaler Artefaktnachweis als normale Spalten.
- `checkpoint_sources`, `checkpoint_tickets`, `checkpoint_proofs`: geordnete
  Beziehungen und Nachweise. Reihenfolge und ursprüngliche Duplikate bleiben
  erhalten; externe Herkunfts-IDs erhalten keine erfundenen lokalen Eltern.
- Die Stream-Identität kommt ausschließlich aus dem Command. Commit/Parent/Tree
  stehen ausschließlich am Plan; das zugehörige Artefakt wird daraus aufgebaut.
- Der Checkpoint-Teil entfällt vollständig aus `command_nodes`. Der neue
  Schreibweg legt ihn ausschließlich relational ab.
- Nullable Feldgruppen, Booleanwerte, Positionsschlüssel und Elternbeziehungen
  sind durch CHECK, PK und FK gesichert. SQLite hat keinen unsigned-64-Typ:
  diese wenigen Skalare sind kanonische Dezimalspalten mit vollständiger
  Bereichsprüfung, keine serialisierten Objekte.
- Der Save-Pfad weist geänderte bereits gepinnte Pläne und Artefakte ab.
  Eingaben werden bei Wiederholung nicht neu geschrieben.
- Der gemeinsam verwendete Rust-Typ `CheckpointContext` beschreibt denselben
  Fachvertrag auf Factory und Runner. Der bestehende JSON-String im Wire-Vertrag
  wird ausschließlich in der Anwendung gelesen/erzeugt, nicht lokal gespeichert.
- Neue Checkpoints erzeugen keine interne `manifest.json`-Vollkopie mehr.
  Historische Manifestpfade bleiben in den ursprünglichen Quittungen erhalten;
  vorhandene Dateien werden weder überschrieben noch gelöscht.

Migration 12 → 13 läuft zusammen mit DDL und Versionswechsel in einer
Transaktion. Sie liest jeweils maximal 16 Command-IDs per Keyset-Seite,
verifiziert die vollständige Checkpoint-Rekonstruktion und entfernt erst danach
den alten Checkpoint-Unterbaum. Unbekannte Attribute, inkonsistente Identitäten,
abweichende Git-Nachweise und nicht verlustfrei rekonstruierbare Kontextkodierungen
blockieren die gesamte Migration. Andere Knotenwerte werden dabei erhalten.
Migrationen aus älteren Journalversionen durchlaufen anschließend denselben Schritt.
Auch die vorausgehende Alt-JSON-Konvertierung prüft jetzt, ob alle gelieferten
Felder in der typisierten Rekonstruktion erhalten bleiben. Unbekannte Attribute
dürfen nicht durch Serdes standardmäßiges Ignorieren still verschwinden.

**Kompatibilität:** zuerst den Server aktualisieren, der neue Checkpoints ohne
Manifestpfad akzeptiert; danach Runner und Attach-Client gemeinsam aktualisieren.
Ein älterer Server verlangt noch einen absoluten Manifestpfad. Ein alter Runner
kann Journal 13 nicht öffnen. Der neue Attach-Client lehnt Journal 12 mit einer
konkreten Migrationsaufforderung ab, statt Daten aus dem alten Baum zu übernehmen.
Die Journalmigration erfolgt beim Runner-Start; es fand kein Produktiv-Rollout statt.

Die übrigen Runner-Inhalte im Objektbaum, Ergebnis-/Eventkopien und die anderen
Seitendateien bleiben ausdrücklich offene Umbauarbeiten. Dieser Schritt ist
keine vollständige Ablösung aller Checkpoint-bezogenen Daten im Gesamtsystem.

### Verifikation dieses Schritts

```sh
TMPDIR=/tmp/opencode python3 scripts/with-test-postgres.py \
  --target x86_64-unknown-linux-gnu -- \
  cargo test -p factory-core -p factory-runner -p factoryd -- --test-threads=2
```

- Core: **8 bestanden**.
- Runner: **127 bestanden**, 3 umgebungsabhängig ignoriert.
- Factory-Library: **164 bestanden, 14 fehlgeschlagen**, 1 Live-Test ignoriert.
  Die weiteren Integrationstest-Binaries wurden in diesem Gesamtlauf wegen der
  Library-Fehler nicht mehr ausgeführt.
- Separater Checkpoint-Lauf über Runner und Factory einschließlich der
  Checkpoint-Integrationstests: **16 bestanden**.
- Dokumentations-/Schema-Prüfungen: **20 bestanden**.

Die **gleichen 14 Factory-Library-Fehler** wurden auf dem unveränderten
Ausgangscommit `d013267` in einem separaten, anschließend entfernten Worktree
mit eigener temporärer PostgreSQL-Instanz reproduziert:

| Gruppe | Fehler |
| --- | --- |
| Merger (4), Push (1), Remote-MCP (1) | Fixtures schreiben die nicht mehr existierende Spalte `commands.data`. |
| Project-Sync (1) | Continuation-FK verweist auf fehlenden Command. |
| Intent-Migrationsfixture (1) | Fehler beim Aufbau/Migrieren der alten Teststruktur. |
| Routing (1), Scheduler (1) | `NotFound` bzw. `Internal` in vorhandenen Tests. |
| Snapshots (3) | Fehlende `service_registration` bzw. ungültige Attachment-Kodierung. |
| Archive-Usage (1) | Abweichende Zuordnung von Continuation-Archivsummen. |

Diese historische Fehlerliste ist inzwischen **behoben**; der vollständige
Factory-Testlauf auf Schema 73 besteht (siehe Fortschreibung unten). Die neuen
Checkpoint-Prüfungen bestehen einschließlich atomarer Kindzeilen-Fehler,
Migrationen aus v1/v12, später Konflikte nach bereits konvertierten Records,
vollständiger `u64`-Werte, NUL/Unicode, unbekannter Unterfelder und der Ablehnung
nachträglicher Änderungen an gepinnten Plänen.

## Dritter Schritt: relationale Repository-Bindungen (Journal 14)

`journal/repositories.sql` und `journal/repositories.rs` ersetzen den
Repository-Unterbaum und die aktive `binding.json`-Quelle durch `repositories`.
Commands verweisen per Fremdschlüssel auf dieselbe Repository-Zeile. Quelle,
Branch, Pfad, Erstellungsmodus, Fortschritt und bestätigte Verzeichnisbindung
werden ausschließlich dort gespeichert.

- Ein partieller Unique-Index erlaubt je Bindungsverzeichnis nur eine bestätigte
  Auswahl. CHECKs sichern Booleanwerte und die Reihenfolge ready/attempted/bound.
- Integritätstrigger verbieten Änderungen der Identität, Rückschritte und das
  Entfernen/Ersetzen einer bereits gesetzten Command-Referenz. Sie synchronisieren
  keine Kopien und erzeugen keine zusätzliche Datenhaltung.
- Der Abschluss schreibt Plan, Command und Bindung atomar. Neue interne
  `binding.json`-Dateien entfallen. Historische Dateien bleiben unverändert.
- Workspace, Veröffentlichung und Projekt-Sync lesen die relationale Bindung.
  Hintergrund-Sync verwendet eine kurze Read-only-Transaktion am tatsächlichen
  Journalpfad und prüft Server-/Runner-Identität und Schema. Ein verschwundenes
  gebundenes Repository wird nicht als unbenutztes Projekt behandelt.

Die Migration 13 → 14 läuft innerhalb der Journal-Upgrade-Transaktion mit
16-ID-Keyset-Seiten. Sie erhält fehlgeschlagene Versuche und vergleicht vorhandene
Sidecars mit den Originalplänen. Unbekannte Attribute, widersprüchliche Kopien,
verwaiste Bindungen, mehrdeutige Pfade und ersetzte Verzeichnisse blockieren mit
einer Wiederherstellungs-/Adapteraufforderung. Bereits konvertierte Zeilen und
DDL werden bei Fehlern zurückgerollt. Unterstützt sind auch beide historischen
flachen Checkpoint-Verzeichnisse sowie der frühere Default für `create_local`.
Unbeteiligte Record-Knoten bleiben erhalten.

**Kompatibilität:** Runner und Attach benötigen jetzt gemeinsam Journal 14;
ältere Journale werden durch Runner-Start migriert. Die oben beschriebene
Server-vor-Runner-Reihenfolge wegen der Checkpoint-Manifestpfade bleibt erforderlich.

### Verifikation

- Vollständiger Runner-Lauf mit isoliertem PostgreSQL:
  **135 bestanden, 0 fehlgeschlagen, 3 umgebungsabhängig ignoriert**.
- Darin **23 Journaltests**, einschließlich acht neuer Repositorytests:
  Round-trip und Wiederöffnung, atomarer Bindungsfehler, SQL-Invarianten,
  unbekannte Felder/Konflikte, erhaltene Fehlversuche, unabhängige Reihenfolge,
  historische Layouts und Symlink-Ablehnung.
- Der Bindungslookup verwendet nach `EXPLAIN QUERY PLAN` den partiellen Index.
  Dies ist kein vollständiger Last- oder Antwortgrößennachweis.
- Testcluster anschließend beendet; kein Produktiv-Rollout und kein Merge.
- Dieser damalige Runner-Lauf führte die Factory-Library-Tests nicht aus;
  deren Fehler sind inzwischen separat behoben.

## Vierter Schritt: Hosting-Quittungen (Journal 15)

`hosting_publications` hält Review-/Command-/Repository-/Branch-Identität,
Versuchsmarkierungen und bestätigte PR-URL. Der Helper öffnet ausschließlich das
passende vorhandene Journal und prüft Version, Server und Runner. Pro Review
verhindert eine Prozesssperre parallele Publisher; die Migration hält dieselbe
Sperre bis nach Commit. Netzwerkoperationen laufen außerhalb der DB-Transaktion.

Die Migration liest passende historische Sidecars, erhält die Originaldateien
unverändert und weist Identitätskonflikte ab. Neue Veröffentlichungen schreiben
ausschließlich die relationale Quittung. Fehlende Quittungen bei vorhandenen
Sidecars blockieren statt erneut zu veröffentlichen. Tests decken unter anderem
verlorene PR-Antworten bei beiden Providern ohne zweiten POST, aktive Publisher,
Rollback und unveränderliche Nachweise ab.

## Fünfter Schritt: native Aktionsquittungen (Journal 16)

`operation_receipts` ersetzt die Unterbäume `container_actions`, `removals` und
`compactions`. Die drei geschlossenen Varianten haben explizite Spalten und
CHECKs, einen Command-FK sowie einen Command-/Request-Index. Request-IDs dürfen
nicht zwischen Commands oder Varianten wiederverwendet werden.

Eingaben sind unveränderlich. Bestätigte Entfernungsnachweise, bereits versuchte
Kompaktierungen und terminale Ergebnisse dürfen nicht zurückgesetzt werden.
Veraltete Record-Saves dürfen gespeicherte Quittungen nicht entfernen. Der
Migrationslauf verarbeitet 16 Commands je Keyset-Seite, vergleicht sämtliche
rekonstruierten Quittungen und entfernt erst danach deren alte Unterbäume.
Unbekannte Felder und widersprüchliche Identitäten führen zum vollständigen
Rollback einschließlich DDL und Versionswechsel.

Nachweise: drei zusätzliche Journaltests, insgesamt **26 Journaltests**.
Geprüft sind alle Kompaktierungszustände, u64-Maximalwerte, NUL/Unicode,
Wiederöffnung, kollidierende Requests, unbekannte Unterfelder, SQL-Invarianten,
Fehlerinjektion und Indexnutzung.

**Aktuelle Kompatibilität:** Runner, Attach und Hosting-Helper benötigen gemeinsam
Journal 18. Repository-Sync verweigert ältere Journale mit Migrationshinweis.
Server weiterhin zuerst aktualisieren. Kein Produktiv-Rollout und kein Merge.

## Factory-Schema 73/74 und Integrationskorrekturen

- Schema 73 speichert native Modell-/Provider-Kennungen als exakte UTF-8-Skalare,
  da PostgreSQL-TEXT keine NUL-Zeichen erlaubt. Es handelt sich nicht um
  serialisierte Objekte. Schema-72-Werte werden verlustfrei konvertiert; neue
  Altbestandsmigrationen verwenden sofort den passenden Skalartyp.
- Schema 74 ergänzt einen geschlossenen Harness-Adapter: geordnete
  `instructions` einschließlich Duplikaten sowie `mcp:{}` und
  `mcp:{servers:{}}`. Fehlend, leer und explizit vorhanden bleiben verschieden.
  Aktuelle Projektkonfiguration und historische Command-Eingaben besitzen
  getrennte, fachlich begründete Eigentümerbeziehungen.
- Instruktionspfade stehen in `project_harness_instructions` beziehungsweise
  `command_harness_instructions`; Präsenzkennzeichen stehen am jeweiligen
  Setup. Keine Dokumentablage. Lesen erfolgt mengenorientiert für die
  ausgewählten Eigentümer; Command-Listen laden keine Harness-Inhalte.
- Nicht unterstützte MCP-Server oder andere Harness-Felder blockieren mit
  Adapterhinweis. Die vormals nichtleere Setup-Fixture wurde wiederhergestellt
  und prüft jetzt die echte relationale Speicherung und historische Pinning.
- Scheduler-Abhängigkeiten verwenden konsistente Textkollation. Wissensersetzung,
  Reboot-Erkennung und Recovery-Konfigurationsübernahme lesen und schreiben die
  typisierten Beziehungen. Obsolete Integrationstest-SQLs sind umgestellt.

Vollständiger Lauf vor dem Harness-Schritt:

```sh
TMPDIR=/tmp/opencode python3 scripts/with-test-postgres.py \
  --target x86_64-unknown-linux-gnu -- \
  cargo test -p factoryd -p factory-runner --no-fail-fast -- --test-threads=1
```

Runner **141 bestanden / 3 ignoriert**; Factory-Library **178 bestanden /
1 ignoriert**; sämtliche ausgeführten Factory-Integrationstests bestanden.
Zusätzlich ignoriert: explizite OpenCode-Binärdatei und manuell bereitgestellte
Importkopie. Der anschließende vollständige Schema-74-Lauf besteht ebenfalls:
Library **179 bestanden / 1 ignoriert**, alle ausgeführten Integrationstests
einschließlich beider Harness-Tests bestanden.
Alle Testcluster wurden beendet. Die sequenzielle Ausführung berücksichtigt,
dass die bisherigen Wartungstests bei parallelen Testschemas wegen des
datenbankweiten Advisory-Locks absichtlich Arbeit vertagen können.

## Sechster Schritt: Session-Beobachtungen (Journal 17)

`session_observations` und `session_observation_messages` ersetzen den
`excerpt`-Unterbaum vollständig. Session-ID, Revision, Aufnahmezeit,
optionaler Titel/Aktivität sowie geordnete Nachrichten sind explizite Spalten.
Originaltext, NUL/Unicode, doppelte Nachrichten-IDs, leere Listen und
fehlende/leer vorhandene Metadaten bleiben erhalten.

Ein Save kann dieselbe Revision nur unverändert wiederholen und darf weder
Session-Identität austauschen noch Revisionen zurücksetzen. Header und sämtliche
Nachrichten werden gemeinsam geschrieben. Die Migration liest Keyset-Seiten,
prüft vollständigen Round-trip und rollt bei unbekannten Feldern vollständig
zurück. Die gemeinsamen Wire-Typen lehnen unbekannte Excerpt-Felder explizit ab.

Nachweise: **29 Journaltests**, davon drei neue Beobachtungstests; vollständiger
Runner-Lauf **144 bestanden / 3 umgebungsabhängig ignoriert**. Zusätzlich
Konsistenz bei fehlerhaftem Nachrichten-Insert und Wiederöffnung nach Commit.

## Siebter Schritt: gepinnter Runner-Harness (Journal 18)

Factory und Runner verwenden gemeinsam `NativeHarness` aus `factory-core`.
Workspace-Pläne und Git-Ausführungen speichern dieselben unterstützten Formen
in normalen Präsenzspalten und geordneten `workspace_harness_instructions` /
`git_harness_instructions`. Damit akzeptiert der Server keine unterstützte
Harness-Variante mehr, die der neue Runner anschließend nur als leeren Marker
speichern könnte.

Die beiden zuvor einzeiligen Plan-Schreiber bestätigen nun Header und
Instruktionen ausdrücklich in einer Transaktion. Bereits gepinnte Specs
dürfen nicht nachträglich verändert werden. Migrationen aus Journal 17 erhalten
die bisherigen leeren Marker; frühere Dokumentmigrationen verwenden sofort
denselben typisierten Adapter.

Nachweise: drei zusätzliche Tests für sämtliche unterstützten Formen,
NUL/Unicode, doppelte Pfade, Wiederöffnung, unveränderliche Specs, Upgrade aus 17
und Rollback eines fehlerhaften Kind-Inserts. Vollständiger Runner-Lauf:
**147 bestanden / 3 umgebungsabhängig ignoriert**, darunter **32 Journaltests**.

## Restarbeiten

Vollständiger Unterattribut-/Variantenabgleich, DDL und Constraints, Ablösung aller
generischen Bäume und Seitendateien, Factory-Umstellung, koordinierter Wire-Vertrag,
verlustfreie Migration sowie die zugehörigen Konsistenz- und Lastnachweise bleiben
offen. Die oben bestandenen Tests sind kein Nachweis dieser ausstehenden Arbeiten.

Konkrete nächste Umbaugrenzen:

1. `command_nodes`: Command-Eingaben, Agent-Ausführung, Archive-Outbox,
   Antwortquittungen und verbleibende Review-/Ergebnisdaten müssen vollständig
   eigene fachliche Spalten/Beziehungen bekommen. Zugehörige Header-Projektionen
   dabei ablösen, nicht zusätzlich weiterpflegen.
2. Factory-Frageversionen in Event-/Replay-Quittungen müssen auf unveränderliche
   fachliche Referenzen umgestellt werden. Die aktuellen Payloads sind seit
   Schema 76 in festen Form-/Permission-Relationen gespeichert; der frühere
   `question_payload_nodes`-Baum ist entfernt. Verlorene Waiter erhalten.
3. `archive_message_nodes`: versionierte native Nachrichten-/Tooladapter
   einschließlich Originalargumenten und Ergebnissen. Unbekannte Varianten mit
   Command-/Nachrichten-ID und fehlendem Adapter melden; kein generischer
   Ersatzspeicher und kein Abschneiden.
4. `event_nodes` / `request_nodes`: fachliche Ereignisvarianten und unveränderliche
   Replay-Quittungen mit historischen Referenzen statt weitergeschriebener
   Objektbäume. Migration aller Altquittungen muss nachgewiesen sein.
5. Übrige unabhängige Seitendateien und Eingabekopien, vollständiger
   Attribut-/Invariantennachweis sowie koordinierte Kompatibilitäts- und
   Größen-/Abfrageprüfungen. Erst danach kann das Gesamtziel als abgeschlossen
   gelten; der derzeit grüne Teststand allein genügt dafür nicht.
