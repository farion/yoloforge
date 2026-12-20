# Datenbank-ERM

**Sollvorschlag:** [Fachliches relationales Zielmodell](proposal/README.md),
mit eigenständigem Runner-Journal und vollständiger Alt–Neu-Tabellenzuordnung.
Der Vorschlag ist kein bereits umgesetztes Schema. Die folgenden Diagramme
beschreiben den damaligen Stand von Factory-Schema 78.

UML-basierte Entity-Relationship-Modelle dieses dokumentierten Stands:

Seit Schema 151 ist die damalige Runner-Neustartsperre vollständig entfernt;
die Migration löscht auch deren Reservierungstabelle. In den älteren Diagrammen
ist diese Tabelle noch enthalten und gehört nicht mehr zum aktuellen Schema.

| Komponente | LAML-Quelle | Gerendertes Diagramm | Umfang |
| --- | --- | --- | --- |
| Factory (`factoryd`, PostgreSQL 16+, Schema 78) | [factory.laml](factory.laml) | [factory.svg](factory.svg) | 408 Tabellen, 6.238 Spalten, 652 SQL-FKs + 15 ergänzende logische Assoziationen |
| Runner-Journal (SQLite, `user_version=20`) | [runner.laml](runner.laml) | [runner.svg](runner.svg) | 106 Tabellen, 2.159 deklarierte Spalten + 104 implizite `rowid`s, 104 SQL-FKs + 8 ergänzende logische Assoziationen |

SVG im Browser separat öffnen und hineinzoomen. **Jede Tabelle steht genau
einmal als UML-Klasse mit Attributbereich im Diagramm.** Es gibt keine Pakete,
Referenzkarten, Kopien oder Stellvertreter. Assoziationen verbinden unmittelbar
die tatsächlichen Tabellen; Kardinalitäten stehen an beiden Enden.

**Renderer-Einschränkung:** Die LAML-Quellen verwenden `type: class` und sind
syntaktisch und hinsichtlich ihrer Referenzen geprüft. Der installierte
LAML-Compiler scheitert beim vollständigen Routing der direkten Assoziationen,
auch nach Layoutversuchen. Die SVGs sind deshalb **nicht als erfolgreich von
LAML gerendert oder geometrisch validiert auszugeben**. `render.py` liest die
Klassen, Attribute und Assoziationen direkt aus der jeweiligen `.laml`-Datei und
rendert sie ausdrücklich mit Graphviz (`dot`). Keine Verbindung wird entfernt,
um einen erfolgreichen LAML-Build vorzutäuschen. Die Diagrammdefinition bleibt
die LAML-Datei; ein erfolgreicher nativer LAML-Gesamtbuild bleibt offen.

## Notation und Geltungsbereich

- **PK**: Primärschlüssel; zusammengesetzte Schlüssel stehen zusätzlich als
  `PK: a, b` im Klassenkopf.
- **FK**: deklarierter SQL-Fremdschlüssel. Spalten und referenzierte
  Zielspalten stehen an der Assoziation, einschließlich zusammengesetzter FKs.
  Blaue, durchgezogene Assoziationen zeigen deklarierte SQL-Constraints.
- **UQ**: deklarierter UNIQUE-Constraint. Zusammengesetzte Constraints sind
  separat aufgeführt; Teilspalten werden nicht fälschlich einzeln als eindeutig
  markiert.
- **NN / NULL**: NOT NULL bzw. nullable. PostgreSQL-Identity-Spalten sind
  implizit NOT NULL. Bei SQLite kann dagegen ein `TEXT PRIMARY KEY` ohne
  explizites NOT NULL weiterhin NULL zulassen. Der aktuelle Runner deklariert
  seine TEXT-Primärschlüssel ausdrücklich NOT NULL.
- **Violett / LOGICAL**: im Anwendungscode belegte Beziehung **ohne**
  SQL-FK-Constraint. In den SVGs zusätzlich gestrichelt dargestellt (eine
  Diagrammkonvention, keine UML-Abhängigkeit). Die Belegstellen stehen direkt
  vor der jeweiligen LAML-Assoziation. Die ergänzten logischen Beziehungen sind
  kuratiert, keine Behauptung einer vollständigen Analyse aller Laufzeitbezüge.
- In der LAML-Quelle markieren Typ-Aliase wie `TEXT_NULL` die Nullbarkeit und
  `NUMERIC_20_0` den SQL-Typ `NUMERIC(20,0)`, weil der aktuelle UML-Memberparser
  nur einfache Typreferenzen akzeptiert. Primär-/Fremdschlüsselattribute sind
  farblich markiert. Die SVGs schreiben SQL-Typen und `[PK, FK, NN/NULL]` aus.
- SQL-Definitionen einschließlich IDENTITY, GENERATED und DEFAULT bleiben
  vollständig in `*.schema.json` erhalten.
- Der aktuelle Stand enthält keine JSON-/JSONB-Spalten. Frühere Dokument- und
  Metadatenspalten, die Migration 71 entfernt, gehören nicht zum Zielmodell.
- **IMPLICIT**: versteckte SQLite-`rowid`. `identity.id` ist als
  `INTEGER PRIMARY KEY` bereits deren Alias; dort gibt es keine zweite Spalte.
- Linien sind **UML-Assoziationen ohne Navigationspfeile**, keine Vererbung oder
  Komposition. `0..*` am Quellende und `1` am Zielende bedeuten: beliebig viele
  Quelldatensätze je Ziel, genau ein erforderliches Ziel je Quelle.
  Ein eindeutiger Quell-FK ergibt `0..1` auf der Quellseite; nullable FKs ergeben
  `0..1` auf der Zielseite. Logische Referenzen verwenden `0..1` am Zielende,
  weil ohne SQL-FK der lokale Zielrecord fehlen kann.
- Violette **UNLOGGED / runtime**-Tabellen gehören zum instanzlokalen
  `factory_runtime_*`-Schema. Diese fünf Tabellen werden vom Pool erzeugt und
  beim Freigeben entfernt; sie sind keine dauerhaften Fachtabellen.

Das Runner-Journal definiert **14 SQL-Fremdschlüssel**: `command_nodes` verweist
auf `commands`, `input_purge_receipt_commands` und `input_purge_receipt_verified`
auf `input_purge_receipts`. `checkpoint_operations` verweist auf `commands`,
seine drei geordneten Kindtabellen auf `checkpoint_operations`.
`commands.repository_path` verweist auf `repositories`.
`hosting_publications` und `operation_receipts` verweisen auf `commands`.
`session_observations` verweist auf `commands`, seine geordneten Nachrichten
auf `session_observations`.
Die Harness-Instruktionen verweisen auf `workspaces` beziehungsweise
`target_git_executions`.
Der Checkpoint-Plan wird seit Journal 13 nicht zusätzlich in `command_nodes`
gespeichert. Seit Journal 14 gilt das auch für Repository-Pläne; die normale
Auflösung liest ausschließlich die relationale Bindung statt `binding.json`.
Hosting-Quittungen sind seit Journal 15 relational; seit Journal 16 auch die
Quittungen für Containersteuerung, Entfernung und Kompaktierung.
Seit Journal 17 liegen auch die Session-Beobachtungen außerhalb des Objektbaums.
Journal 18 ergänzt typisierte Harness-Instruktionen in gepinnten Workspace-/Git-Plänen.
Weitere Command-, Stream-, Request- und
Baumknotenbezüge aus der Anwendungslogik sind keine deklarierten FK-Constraints,
werden aber bei entsprechendem Codebeleg separat als LOGICAL gezeigt.
Insbesondere verweist `command_nodes.parent_id` zusammen mit `command_id`
auf einen anderen Knoten desselben Commands.

`target_git_executions.id` ist **kein** einfacher Verweis auf `commands.id`:
Der Runner verwendet je nach Command-Art `stream/{stream_id}/{ownership_epoch}`
oder `command/{id}`. Die logische Assoziation beschreibt diese Schlüsselbildung
aus `target_git.rs`, nicht einen erfundenen FK.

Ein physisches Schema muss nicht vollständig zusammenhängend sein:
Versions-/Cursor-Singletons und unabhängige Konfigurationstabellen haben
teilweise keine deklarierte Referenz. Solche Tabellen werden nicht durch
willkürliche Linien verbunden. Bei der Factory sind die fachlichen Tabellen
über deklarierte FKs verbunden; die früheren
Referenzkopien hatten diesen Zusammenhang fälschlich optisch zerrissen.

Alle Anwendungstabellen und ihre SQL-Spalten sind enthalten. Generische
Knotentabellen wie `command_nodes` werden mit ihren tatsächlich gespeicherten
Attributen gezeigt; ihre dynamischen Inhalte werden nicht als zusätzliche
SQL-Spalten erfunden. Die Nutzdatenmodelle liegen in `factory-core`,
`factory-protocol` und den Runner-Typen. SQL-Views
(`archived_intents`, `active_projects`), Indizes, Sequenzen, Funktionen, Trigger
und PostgreSQL-/SQLite-Systemkataloge sind keine Anwendungstabellen und nicht
als Entitäten dargestellt. Partielle bzw. ausdrucksbasierte UNIQUE-Indizes sind
keine allgemeinen Spalten-UNIQUE-Constraints.

## Quellen und Aktualisierung

Factory: die in `crates/factoryd/src/store.rs` registrierten Migrationen bis
`072_request_latency.sql`, einschließlich der aufgerufenen `migrate*`-Funktionen
unter `src/store/`, deren eingebundener SQL-Dateien und abschließender
Rust-SQL-Batches. Ergänzt wird `runtime.sql` aus dem Datenbank-Pool.
Die Migrationen werden in Aufrufreihenfolge statisch ausgewertet, einschließlich
entfernter Spalten, zusammengesetzter Constraints und `CREATE TABLE … LIKE`.
Runner: `SCHEMA_DDL` in `crates/factory-runner/src/journal/storage.rs` und die
Versionsangabe aus `journal.rs`.
Der Generator benötigt nur Python-Standardbibliotheken und parst die Quellen
ohne SQL-Ausführung. Es werden **keine Datenbanken geöffnet oder gestartet**,
auch keine In-Memory-Testdatenbanken; Factory-Dienste bleiben unverändert.

```sh
python3 docs/database/generate.py
python3 docs/database/generate.py --check
laml check docs/database/factory.laml
laml check docs/database/runner.laml
python3 docs/database/render.py factory
python3 docs/database/render.py runner
python3 -m unittest discover -s docs/database -p 'test_*.py'
```

`render.py` benötigt zusätzlich Graphviz (`dot`). Es ist ein expliziter
Alternativrenderer, kein stiller Fallback eines fehlgeschlagenen LAML-Builds.
Tests prüfen unter anderem jede Tabelle genau einmal, sämtliche Attribute,
alle direkten FK-Endpunkte und die vollständige Menge der gerenderten
Assoziationen.

Die `.laml`-Dateien sind die vollständigen UML-Diagrammquellen.
`*.schema.json` enthält zusätzlich die maschinenlesbare Bestandsaufnahme mit
Spaltendefinitionen und Herkunftspfaden. Beim Schemawechsel zuerst generieren,
dann beide SVGs neu rendern. `laml check` allein prüft nicht das vollständige
Layout und Routing. Ein späterer nativer Build kann mit `laml build` erneut
versucht werden; solange er scheitert, bleibt die obige Einschränkung bestehen.
