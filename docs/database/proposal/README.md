# Vorschlag: fachliches relationales Sollmodell

**Status: Architekturentwurf zur Diskussion, keine freigegebene Migration.**
Der [Umsetzungsstand](implementation.md) dokumentiert implementierte Teilschritte,
Testnachweise und die noch offenen Arbeiten separat vom Sollentwurf.
Ausgangspunkt des Entwurfs: Factory-Schema 72 und Runner-Journal 12.
Die inzwischen begonnene Umsetzung samt freigegebenen isolierten Datenbanktests
ist im Umsetzungsstand dokumentiert; das aktuelle Runner-Journal hat Schema 14.

- [Tabellenkatalog](catalog.md): benannte Zieltabellen, Schlüssel und Zuständigkeit.
- [Runner-Modell](runner.md): eigenständiges Journal, Bedarf je Tabelle und
  Abdeckung der heutigen Record-/Agent-/Archiv-Felder.
- [Alt–Neu-Zuordnung](mapping.md): jede der 160 Factory- und inzwischen 14 Runner-Tabellen.
- [UML-Kernausschnitt](core.svg), [LAML-Quelle](core.laml): ein
  Architektur-Ausschnitt, nicht das vollständige Tabellenmodell.
- [Runner-Kernausschnitt](runner-core.svg), [LAML-Quelle](runner-core.laml):
  die wichtigsten lokalen Journalbeziehungen, keine Factory-Spiegelung.

| Bereich | Ausgangsbasis vor Umsetzung | Benannter Basisentwurf |
| --- | --- | --- |
| Factory | 160, davon 5 Runtime | **148**, davon 2 Runtime |
| Runner | 9, darunter ein vollständiger generischer Objektbaum | **40** lokale Tabellen, **kein** Factory-Katalogspiegel |

Die frühere 63-Tabellen-Runner-Liste wurde entfernt. Die neue Liste folgt den
tatsächlich dauerhaft benötigten Ausführungs-/Recovery-Inhalten. Beim Runner
werden mehr Fachobjekte sichtbar als in den neun heutigen Tabellen; es wird
aber nicht mehr das gesamte Factory-Modell mitgeführt.
Die Zahlen zählen diesen Vorschlag, nicht eine bereits verlustfrei bewiesene
Migration. Fehlende konkrete native Tool-/Event-/Antwortvarianten können
zusätzliche Spalten oder Tabellen erfordern; siehe Abschnitt 3 und 7.

## 1. Leitentscheidung

Nicht Dokumente in viele Tabellen zerlegen, sondern fachliche Objekte,
Versionen, Beziehungen und Zustandsübergänge modellieren.

Vier unterschiedliche Dinge bleiben getrennt:

1. **Identität:** Welches Projekt, welcher Intent, welcher Runner?
2. **Versionierter Inhalt:** Welche Konfiguration und welche Eingabe galt?
3. **Vorgang:** Welcher Command wurde welchem Eigentümer zur Ausführung gegeben?
4. **Nachweis:** Welches Ergebnis bzw. welcher Zustandsübergang wurde beobachtet?

Eine historische Tatsache ist nicht dieselbe Tatsache wie der heutige Zustand.
Ihre Speicherung ist berechtigt. Nicht berechtigt ist, dasselbe aktuelle Objekt
zusätzlich als Objektbaum, Event-Vollkopie und Quittungs-Vollkopie zu pflegen.

### Verbindliches Abnahmekriterium: keine vermeidbaren Inkonsistenzquellen

Tabellenanzahl und Performance sind diesem Ziel nachgeordnet.

- **Eine Autorität je Tatsache:** Keine zwei unabhängig schreibbaren Kopien
  desselben aktuellen Geschäftsstatus, derselben Konfiguration oder desselben
  Ergebnisses. Version, angeforderter Zustand und tatsächliche Beobachtung sind
  ausdrücklich unterschiedliche Tatsachen, nicht beliebig austauschbare Kopien.
- **Integrität in der Datenbank:** Alle dort ausdrückbaren Identitäts-,
  Zugehörigkeits-, Eindeutigkeits-, Varianten- und Wertebereichsregeln werden
  durch FK, UQ, CHECK und passende Schlüssel abgesichert. Ein Anwendungskommentar
  oder ein einzelner erfolgreicher Schreibpfad ersetzt diese Absicherung nicht.
- **Atomare Zustandswechsel:** Fachzustand, zugehörige Beziehungen und
  Wiederholungsnachweis werden innerhalb ihrer Datenbank gemeinsam committed.
  Keine dauerhafte Dual-Write-Phase und keine nachträgliche Hintergrundreparatur
  als regulärer Konsistenzmechanismus.
- **Unveränderliche Ausführungsreferenzen:** Historische Nachweise zeigen auf
  konkrete Versionen/Inkarnationen. Aktuelle Zeiger oder Defaults dürfen sie
  nicht nachträglich umdeuten.
- **Keine vorgetäuschte verteilte Atomarität:** Factory, Runner, Git und Harness
  teilen keine gemeinsame Datenbanktransaktion. Nach verlorener Bestätigung
  wird der Ausgang ausdrücklich als unbekannt/reconcile_required geführt.
  Stabile Operationsidentität, dauerhaftes Write-ahead-Protokoll und
  systemspezifischer Abgleich verhindern einen blinden neuen Versuch.
  Ein erfolgreicher Request ist nicht automatisch ein nachgewiesener Effekt.
- **Kein stiller Konfliktgewinner:** Widersprüchliche Altstände, fremde Ownership
  oder inkompatible Quittungen blockieren den betroffenen Vorgang mit konkreter
  Klärungslösung, statt einen Datensatz still zu überschreiben.

Vor Freigabe muss jede fachliche Invariante einen benannten Speicherort,
einen Durchsetzungsmechanismus und einen Negativ-/Parallelitäts-/Crash-Test
erhalten. Nicht abgesicherte Regeln sind offene Blocker, kein akzeptierter
Restzustand. Die bisherigen statischen Dokumentationstests erfüllen diese
Implementierungsabnahme ausdrücklich noch nicht.

## 2. Die wesentlichen Änderungen

### 2.1 Konfiguration referenzieren statt mehrfach ausschreiben

`configuration_versions` enthält eine unveränderliche Konfigurationsversion.
Rollenmodelle, Skills und MCP-Zuordnungen hängen über eigene fachliche
Relationen daran. Die MCP-Definition einschließlich Argumenten und Runner-Regeln
existiert nur in der referenzierten MCP-Version.

- `factory_configuration` verweist auf den aktuellen Factory-Default.
- `project_versions` verweist auf die Projekt-Konfiguration.
- `intent_versions` verweist optional auf die explizite Intent-Auswahl.
- `execution_contexts` pinnt die Factory-Konfigurationsversion sowie die
  Projekt- und Intent-Version. Die Projekt-/Intent-Konfiguration wird über diese
  Versionen erreicht, nicht zusätzlich als aufgelöste Feldkopie gespeichert.
- Eine spätere Änderung erzeugt eine neue Version und verschiebt den aktuellen
  Zeiger. Bereits eingereihte Arbeit behält ihre alten Referenzen.

Die Auswahlpräzedenz ist weiterhin Intent → Projekt → Factory.
**Nicht gesetzt**, **explizit leer/deaktiviert** und **explizit ausgewählt**
bleiben unterscheidbar. Dazu dienen bekannte Auswahlmodi und echte
Zuordnungstabellen, keine leeren JSON-Dokumente.

Für neue Arbeit werden die dann gültigen Versionen innerhalb einer Transaktion
gepinnt. Ein bestehender Ausführungskontext wird nicht beim Lesen mit den
jeweils neuesten Defaults neu interpretiert. Kleine versionierte Konfigurationen
dürfen gezielt gejoint werden; das ist keine Rekonstruktion aus Dokumentdaten.

Aktuelle Berechtigungen bleiben davon unabhängig: Ein alter MCP-Snapshot
berechtigt nicht dazu, eine inzwischen entzogene Projektfreigabe zu umgehen.
Ein historischer Credential-Verweis hebt einen Widerruf nicht auf.
Eine vorhandene Credential-Verwaltung ist nicht pauschal als JSON-Ausnahme
freigegeben. Credential-Handles rechtfertigen keine neue JSON-Nebenablage.
Bekannte API-Key-/OAuth-Felder sind in der zuständigen geschützten Ablage
einzeln typisiert zu behandeln; für undurchsichtigen SDK-Zustand bleibt ein
vollständiger Adapter bzw. eine konkrete Ausnahme vorab zu klären.

### 2.2 Eine Eingabe, eine geplante Session-Fortsetzung, ein Command

`instructions` hält die unveränderliche Nutzereingabe. Anhänge referenzieren
Dateiobjekte; die Bytes werden nicht in jeder Kopie der Eingabe gespeichert.

`session_turns` beschreibt eine vorgemerkte Eingabe:
Session, Reihenfolge, Instruction, Ausführungskontext und Planungszustand.
Das ersetzt Direct-Pending-, Session-Prompt-Queue- und Deferred-Turn-Sondermodelle.

Erst wenn Vorgänger, Runtime und Eigentum eine Ausführung erlauben, wird ein
Command angelegt. `agent_commands.turn_id` ist eindeutig; die Planungszeile
enthält nicht nochmals eine vollständige Command-Struktur. Ein expliziter Retry
erzeugt einen neuen Turn/Command und darf dieselbe Instruction referenzieren.
Steering und ungeöffnete Entwürfe bleiben ausdrückliche, unterschiedliche Modi.

`prompt_renderings` ist der unveränderliche **tatsächlich gesendete Prompt** mit
Renderer-Version und Quellenreferenzen. Er kann Kontext und Systemanweisungen
enthalten und ist deshalb fachlich nicht identisch mit der Nutzereingabe.
Es gibt keinen zweiten unabhängig veränderlichen `user_prompt`-Spiegel.

### 2.3 Eigentum ist eine eigene Entität

`stream_assignments` beschreibt die Zuweisung eines Streams an eine bestimmte
Runner-Registrierung mit Ownership-Epoch. Ein Command referenziert diese
Zuweisung. Runner, Registrierung, Stream und Epoch werden nicht in jeder
Untertabelle erneut als unabhängige Zustände geführt.

Eine Neuzuweisung erzeugt eine neue Assignment-Zeile. Alte Commands und
Stoppnachweise bleiben an der alten Identität. Je Stream darf höchstens eine
Assignment-Zeile offen sein. Vor dem Queueing existiert nur der geplante Turn;
kein halb konfigurierter Command darf versehentlich ausgeliefert werden.

Sessions sind eigene fachliche Objekte, nicht nur aus einem Root-Command
abgeleitete IDs. `sessions.kind` unterscheidet Arbeits-, Direct-, Orchestrator-,
Supervisor- und Release-Agent-Sessions. Manuelle Übernahme und Queue-Sperre sind
Session-Regeln, keine zusätzliche Kopie des Commands.

### 2.4 Unveränderliche Ergebnisse und Nachweise

`execution_results` enthält unveränderliche, typisierte Ergebnisse mit eigener
ID und Command-Bezug. Der akzeptierte Ergebnisverweis am Command ist die
Autorität dafür, welches Ergebnis gilt. Späte oder abweichende Quittungen
überschreiben keinen früheren Nachweis.

Git-, Review-, Workspace-, Checkpoint- und Agent-Ergebnisse sind eine geschlossene
fachliche Summe. Im Basisentwurf werden ihre bekannten Spalten in einer Tabelle
mit `kind` und vollständigen Varianten-CHECKs gehalten. Es gibt keine generische
Payload-Spalte. Acht 1:1-Tabellen nur zur künstlichen Normalisierung sind nicht
erforderlich; fachlich gebotene spätere Untertypen bleiben möglich.

`termination_requests` referenziert die konkrete unveränderliche
`command_runtime_bindings`-Zeile und gegebenenfalls `execution_results`.
Container-ID, Startzeit, Daemon, Workspace und Ergebnis werden nicht nochmals
als eigene Termination-Kopie geführt. `removal_proofs` ist ein eigener
unveränderlicher Mess-/Beobachtungsnachweis.

Publication, Review und Runtime-Steuerung besitzen strukturierte Zustände.
Ein Textpräfix in einer Zusammenfassung ist nicht länger Statusautorität.
Originale Zusammenfassungen bleiben als Ergebnistext erhalten.

### 2.5 Verlauf ohne vollständige Objektkopien

`domain_events` enthält einen kleinen, commitgeordneten Umschlag:
Sequenz, Ereignisart, Zeit, Akteur/Request und bekannte typisierte Kontext-FKs.
Fachliche Details liegen in `intent_changes`, `command_changes`,
`session_changes`, `release_changes` und `control_changes`.

Ein Intent-Änderungsereignis referenziert die konkrete Intent-Version und den
historischen Übergang. Es speichert nicht nochmals Titel, Prompt, Anhänge und
Konfiguration als generischen Baum. Dasselbe gilt für Command-Ergebnisse.
Neue Ereignisvarianten benötigen ein explizites Schema bzw. einen bekannten
Diskriminator mit passenden Constraints, keinen offenen `other`-Payload.

`event_sequence` erhält die vorhandene transaktionale Commit-Reihenfolge.
Ein bloßer Austausch durch eine PostgreSQL-Sequenz wäre dafür nicht gleichwertig.

### 2.6 Wiederholungsquittungen sind Referenzen auf historische Ergebnisse

`mutation_requests` enthält Request-ID, authentifizierten Geltungsbereich,
Operationsart, Fingerprint, Abschlusszustand und Antwort-Vertragsversion.
Operationstypisierte `request_*_results` verweisen auf die unveränderliche
Version, den konkreten Übergang oder den Ergebnisdatensatz.

Eine Wiederholung wird aus **diesem historischen Ergebnis** beantwortet,
nicht aus dem heutigen Projekt/Intent. Mehrteilige Antworten verwenden geordnete
Zeilen der jeweiligen typisierten Ergebnistabelle. Jeder Request hat genau
einen zum Operationstyp passenden Antworttyp.

Dies ist noch keine nachgewiesene DTO-Kompatibilität: Jede bestehende
Mutation muss feldweise abgebildet werden, einschließlich Fehlersemantik,
leerer Werte und damaliger Rechte-/Ownership-Prüfung. Antwortfelder, die nicht
aus einem historischen Fachdatensatz folgen, müssen ausdrücklich ergänzt
werden. Ein allgemeines serialisiertes Antwortdokument ist kein Ersatz.

### 2.7 Dateien und Freigabe zur Löschung

`file_objects` hält Inhaltsidentität, Umfang und Upload-Zustand;
`file_chunks` die tatsächlichen Originalbytes. Auch eine kleine Datei kann ein
einziger Chunk sein; es gibt keine zusätzliche Inline-Vollkopie.
`instruction_attachments`, `skill_files` und `archive_files` referenzieren diese
Objekte. Dateiname, MIME-Typ, Position und ursprüngliche URI gehören zur
jeweiligen Verwendung, nicht zwingend zur globalen Inhaltsidentität.

Die Löschung entfernt zuerst ausdrücklich freigegebene Verwendungsbezüge.
Andere aufbewahrte Intents/Sessions schützen gemeinsam referenzierte Bytes.
Ein Hash-Duplikat ist keine Löschberechtigung. Historische Metadaten und
Löschquittungen bleiben erhalten. Keine ungefragte Löschung bestehender Kopien.

### 2.8 Variable Formulare sind nicht dasselbe wie generische Dokumentbäume

Release-Attribute werden bereits durch ein fachliches Manifest definiert.
`release_definitions`, `release_fields` und `release_field_choices` bilden diese
versionierte Definition ab. `release_field_values` referenziert ein tatsächlich
definiertes Feld und verwendet ausschließlich die zum Feldtyp passenden
Boolean-/Zahl-/Text-/Optionsspalten.

Analog besitzen Fragen echte Felder, Optionen und Antworten. Freie
`key/value_kind/parent_id`-Objektbäume entfallen. Unbekannte Schlüssel dürfen nicht
als zusätzliche Release-Werte oder Fragefelder hineingeschrieben werden.

## 3. Grenze des Vorschlags: beliebige native Tool-/OpenCode-Daten

Das heutige Archiv akzeptiert `serde_json::Value` mit beliebigen neuen Strukturen.
Ein endliches fachliches Schema kann **nicht gleichzeitig jede beliebige künftige
Struktur verlustfrei aufnehmen**, ohne wieder eine generische Ablage zu werden.

Der vorgeschlagene strikte Weg:

1. Unterstützte OpenCode-/Tool-Verträge benennen und versionieren.
2. Bekannte Nachrichten-/Part-/Tool-Varianten ausdrücklich typisieren.
3. Datei-, Shell- und Patch-Operationen sind im Basiskatalog enthalten.
   Weitere tatsächlich verwendete Tools brauchen eigene fachliche Adapter.
4. Für unbekannte Bestandsformen wird die Migration gestoppt, nicht abgeschnitten.
5. Zur Laufzeit wird ein unbekannter Vertrag als konkreter Blocker mit der Lösung
   „Adapter/Schema ergänzen bzw. unterstützte Version verwenden“ gemeldet.
   Kein endloser Wartezustand und kein stiller Datenverlust.

Eine alternative Originaldaten-Ausnahme müsste vorher präzise beschrieben und
von dir freigegeben werden. **Dieser Vorschlag enthält keine solche Freigabe
und keine versteckte JSON-/BLOB-/EAV-Payloadablage.**
Tool-Ausgabetext und tatsächliche Datei-/Bildbytes sind von serialisierten
fachlichen Objekten zu unterscheiden.

Deshalb ist die gezählte Tabellenliste ein **Basisentwurf für die benannten
Verträge**, keine Behauptung, bereits jede native Bestandsform modelliert zu
haben. Auch alle bisherigen Event-/Antwortvarianten benötigen vor einer
Migration den vollständigen Feldabgleich.

## 4. Runner: gleicher Vertrag, anderes Verantwortungsgebiet

Der Runner bleibt eine eigene SQLite-Datenbank. Er übernimmt nur das konkrete
ausgewählte Ausführungspaket. Command-/Request-/Message-IDs bleiben
wiederholungssicher; lokale Betriebsobjekte besitzen lokale fachliche IDs.

Der erste portable Katalog war dafür zu breit. Ein Runner braucht insbesondere
keine vollständige Factory-/Projekt-/Intent-Konfigurationshierarchie und keinen
Katalog aller Rollenmodelle. Er bekommt die für den konkreten Command bereits
ausgewählten, unveränderlichen Ausführungseingaben. Diese werden lokal typisiert
als einzige Eingabequelle gespeichert, nicht zusätzlich neben einem vollständigen
Record-Baum. Factory-seitige Secret-/Credential-Inhalte werden nicht repliziert.
Verweise auf nicht lokal gespeicherte Serverobjekte bleiben externe Identitäten,
keine fingierten lokalen FKs.

Für jede lokale Tabelle muss ein konkreter Bedarf nachgewiesen werden:
Ausführung ohne Factory-Verbindung, Wiederanlauf nach Crash, Wiederholung einer
irreversiblen Aktion, ausstehende Zustellung oder freigegebene Löschung.
Ein serverseitiges Objekt verdient nicht allein deshalb eine lokale Tabelle,
weil es im Factory-Modell existiert. Stets gemeinsam verwendete 1:1-Daten
werden nicht ohne fachlichen Grund in weitere Tabellen zerlegt.
Der lokal benötigte Teil braucht einen eigenen versionsgebundenen Wire-Vertrag,
keine Datenbankspiegelung. [runner.md](runner.md) nennt die 40 Basis-Tabellen
und ordnet jeden heutigen Record-, Agent- und Archive-Cursor-Feldnamen zu.
Diese Inhaltsabdeckung ersetzt noch keinen vollständigen nativen Feldabgleich.

Nur der Runner besitzt die lokalen Zustände:

- Empfang und Meldung eines Commands,
- tatsächlich ausgeführte Container-/Git-/Dateioperationen,
- sicher wiederaufnehmbare Prompt-Zustellung,
- Upload-Fortschritt und lokale Löschquittungen.

Ein Git-Ausführungsschlüssel wird in typisierte Felder zerlegt:
entweder Command-ID oder Stream-ID plus Epoch, mit XOR-CHECK und eindeutigen
Constraints. Die heutige Textkodierung bleibt während der Migration verlustfrei
auflösbar; sie ist kein FK auf `commands.id`.

**Alle mehrteiligen Journal-Schreibvorgänge sind Transaktionen.**
Empfang, fachliche Eingabedaten und Outbox-Auftrag werden gemeinsam geschrieben.
Nachweise für irreversible Git-/Container-Aktionen werden vor/nach der
jeweiligen Aktion entlang eines ausdrücklich definierten Recovery-Protokolls
gepflegt. Ein Crash darf keine neue „frische“ Ausführung vortäuschen.

## 5. Integritätsregeln

- IDs: PostgreSQL `uuid`; SQLite passend validiertes TEXT/BLOB mit festem
  Codec. Nicht semantisch verschiedene IDs in einem generischen Owner-Feld.
- Fachzeitpunkte: PostgreSQL `timestamptz`, SQLite UTC-Epoch in INTEGER mit
  dokumentierter Einheit. Native Zeit-/Zahlbereiche erst nach Bestandsprüfung
  vereinheitlichen; kein ungeprüftes Abschneiden von `u64`.
- Auswahl-/Statuswerte: bekannte Enum-/CHECK-Werte, keine frei interpretierbaren
  Statusstrings oder aus Zusammenfassungen abgeleiteten Steuerbefehle.
- Versionstabellen unveränderlich; Geschäftsstatus und aktuelle Zeiger nur in
  ihren eindeutig benannten Root-/Vorgangstabellen.
- Korrekturen und nachgewiesene Legacy-Widersprüche erzeugen neue Versionen bzw.
  einen fachlichen Klärungsfall. Widersprüchliche Kopien nicht still überschreiben.
- PK/UQ für fachliche Identität und Reihenfolge, FK für konkrete Beziehungen.
  Beispielsweise `(assignment_id, epoch)` nicht unkontrolliert separat pflegen.
- Zusammengesetzte FKs bzw. gezielte Transaktionsprüfungen verhindern fremde
  Projekt-, Frage-, Definitions- und Ergebniszuordnungen. Eine FK auf eine ID
  allein ersetzt keine Ownership-Prüfung.
- Genau ein zulässiger Untertyp je Tool-/Antwort-/Ergebnisart; passende
  Varianten-CHECKs und Unique-Constraints. Keine polymorphen `owner_type/owner_id`.
- Temporäre Edit-/Recovery-/Release-Leases behalten ihren Zweck und ihre
  Eigentumsprüfung; eine gemeinsame Tabelle ist kein pauschales globales Lock.
- Kein automatisches Löschen historischer/gelöschter Entitäten via breit
  gesetztem `ON DELETE CASCADE`. Cascade nur bei tatsächlich gemeinsamem,
  ausdrücklich freigegebenem Lebenszyklus.
- Fehlender Konfigurationsdatensatz, explizit leere Auswahl und Tombstone sind
  unterschiedliche fachliche Zustände.

## 6. Datenzugriff

Listen arbeiten direkt auf den benötigten typisierten Tabellen und Indizes,
mit stabiler Sortierung, eindeutigem Tie-Breaker, Cursor und festem LIMIT.
Filter und Berechtigungen gelten vor dem LIMIT.

Details, Nachrichtenteile, Tool-Ausgaben, Release-Logs und Events werden erst
bei Bedarf und paginiert geladen. Zuordnungen für eine sichtbare Seite werden
mengenorientiert geladen. Kein globaler Vollsnapshot, kein Client-seitiges
Nachpaginieren, keine zusätzliche Lesetabelle oder Synchronisierung.
Die Grenze von 200.000 Byte bleibt für normale Listen-/Snapshot-Antworten
verbindlich. Große Inhalte werden nicht abgeschnitten, um sie einzuhalten.

## 7. Umstellung – erst nach Freigabe

1. Vollständigen Feld-/Variantenkatalog der tatsächlich gespeicherten Daten
   erstellen, ohne unbekannte Werte zu verwerfen.
2. Besonders Runner-Projektion und Objektbaum auf Widersprüche prüfen; Autorität
   nicht ungefragt festlegen. Kontext-/Versionen der früheren Ausführung
   erhalten, nicht mit heutigen Defaults ersetzen.
3. Alle API-/Runner-/Desktop-Verträge und Wiederholungsantworten abbilden.
4. Verlustfreie Migration, FK-/Ownership-Prüfungen und transaktionale
   Schreibpfade gemeinsam implementieren. Keine dauerhafte Dual-Write-Haltung.
5. Crash-/Replay-/Löschschutz-/Rollback-/Größen-/Paging-Regressionen durchführen.
   Datenbanktests benötigen dafür deine ausdrückliche Freigabe.
6. Antwortgrößen, wiederholte Antwortzeiten, Abfrageanzahl und Indexnutzung
   nachweisen. Compile-/statische Tests ersetzen diesen Nachweis nicht.

**Offen vor Umsetzung:** native Tool-/Message-Varianten, vollständige
Event-/Quittungsfelder, Altbestandskonflikte, Bestandswerte außerhalb der
Zieltypen sowie das gemeinsame Server-/Runner-Vertragsupgrade.
Die Alt–Neu-Zuordnung deckt Tabellen ab, aber ersetzt noch keine verlustfreie
Spalten- und Datenmigration.

## 8. Prüfung des Entwurfs

```sh
python3 -m unittest discover -s docs/database -p 'test_*.py'
laml build docs/database/proposal/core.laml docs/database/proposal/core.svg
laml build docs/database/proposal/runner-core.laml docs/database/proposal/runner-core.svg
```

Die statischen Prüfungen sichern eindeutige Katalognamen, Zählung, vollständige
Alt-Tabellenabdeckung, bekannte Zieltabellen, die genannten Runner-Feldnamen,
Dokumentationslinks und die Abgrenzung des Runner-Modells vom Factory-Katalog ab.
Die beiden **Kernausschnitte** wurden mit LAML vollständig gebaut; das ist keine
Geometrieprüfung eines noch nicht gezeichneten vollständigen Ziel-ERMs.
Diese statischen Prüfungen belegen keine implementierte Migration.
Die inzwischen ausgeführten Datenbank-/Rollback-/Prozessabbruchtests und die
bekannten Bestandsfehler stehen im [Umsetzungsstand](implementation.md).
