# PostgreSQL-Verifikation und Rollout auf rs9tm

Stand: 2026-12-01. Die Prüfungen liefen mit isolierten Datenbanken und
Testprozessen. Die produktive Factory und der native Runner auf `rs9tm`
blieben aktiv; die produktive SQLite-Datei wurde nur über die Backup-API gelesen.

## Nachgewiesen

- Factory: **226 Tests bestanden**; Runner: **87 Tests bestanden**.
  Je drei Tests sind standardmäßig ignoriert. Der ignorierte Import-Lesetest
  wurde zusätzlich explizit erfolgreich ausgeführt.
- Linux x86-64: eingebettetes PostgreSQL startet ohne Installation/Download,
  hält die Besitzsperre, erhält Daten bei Neustarts und beendet sich mit der
  Factory. Nach `SIGKILL` wird der verwaiste Server kontrolliert ersetzt.
- Leere, ungültige und unerreichbare `DATABASE_URL` führen zum Startfehler,
  ohne eine lokale Datenbank anzulegen.
- Prozess-Smoke mit eingebetteter **und** externer Datenbank: zwei Runner,
  CLI-Clients, Request-Replay, Ereignisse, Knowledge, Neustarts und zwei
  voneinander getrennte Git-Workspaces einschließlich erhaltener Dirty-Dateien.
- MVCC-/Pool-Tests: Leser blockieren nicht an uncommitteten Schreibvorgängen,
  Snapshots bleiben konsistent und Live-Zustand bleibt instanzgebunden.
- Konsistentes `rs9tm`-Backup (SQLite-Schema 59): **102.124 Zeilen** aus
  72 Quelltabellen nach Schema 61 importiert; Inhaltsprüfsummen, Zeilenzahlen,
  Fremdschlüssel und Event-High-Water-Mark **41979** geprüft.
- Derselbe Import funktioniert mit dem Python/psycopg aus dem tatsächlich
  gebauten Server-Container. Das importierte Store öffnet sich auch über die
  Rust-Store-Schnittstelle; Snapshot, Historie, Modellkonfiguration und Knowledge
  sind lesbar.
- Ein nicht leeres Ziel wird unverändert abgewiesen. Ein unterbrochener Import
  rollt sowohl DDL als auch Daten zurück.
- Serverpaket und Docker-Image gebaut; Container mit nicht privilegiertem Benutzer,
  schreibgeschütztem Root-Dateisystem und eingebettetem PostgreSQL wird healthy.
- Die Ansible-Rolle besteht Syntaxprüfung und 18 Konfigurationstests.

Die Tests fanden und behoben einen JSON-Objekt/Array-Portierungsfehler beim
Entfernen eines Modellzugangs sowie ein Shutdown-Problem mit noch laufenden
Hintergrundtasks. PostgreSQL-Testfixtures und der Prozess-Smoke wurden an
typisierte JSON-Werte, bereits migrierte Quelldaten und einen ruhenden
Persistenz-Prüfpunkt angepasst. Ein Gesamtlauf erschöpfte Dockers standardmäßige
64 MiB Shared Memory und löste einen PostgreSQL-Neustart aus. Die Container-
Konfiguration wurde deshalb auf 256 MiB angehoben; der Factory-Gesamtlauf
bestand anschließend. Ein paralleler Runner-Locktest modelliert das Ende der
OS-Lease jetzt explizit, statt von der fork/exec-Zeit anderer Tests abzuhängen;
die Runner-Suite bestand danach ebenfalls vollständig.

## Ansible-Änderungen

Direkt im bestehenden, uncommitteten Arbeitsstand unter
`rs9tm:/opt/install/ansible`:

- `roles/yoloforge/templates/docker-compose.yml.j2`: `DATABASE_URL`,
  256 MiB Shared Memory für PostgreSQL und 60 Sekunden Shutdown-Frist.
- `roles/yoloforge/tasks/main.yml`: Paketprüfung vor Änderung der Compose-Datei,
  Sicherung der vorherigen Compose-Datei, Migration vor dem Factory-Start.
- `roles/yoloforge/tasks/postgres.yml`: Runner/Factory stoppen, finales
  SQLite-Backup erstellen, atomar importieren, Commit-Receipt ablegen.
  Wiederholungen prüfen das bereits migrierte Schema. Fehler lassen Writer
  gestoppt und nennen Wiederanlauf-/Rückfallmöglichkeiten.
- `roles/yoloforge/tests/test_release_config.py`: Variablen- und Ablaufprüfungen.
- `group_vars/backups.yml`: YoloForge-PostgreSQL in die bestehenden DB-Backups
  aufgenommen.

Das Releasepaket enthält jetzt das eigenständige Migrationstool; die Images
enthalten psycopg und die TLS-Laufzeitbibliothek. Die alte SQLite-Datei und der
bisherige `/data/factory.sqlite3`-Hilfsdateipräfix bleiben erhalten.

## Produktionswechsel

Release **0.2.0** wurde auf dem eigenen Release-Branch vorbereitet und am
2026-12-01 erfolgreich auf `rs9tm` ausgerollt. Der vorherige produktive Stand
war **0.1.68**. Dessen fachliche Fixes sind enthalten; zusätzlich
wurden Heartbeat-Entkopplung und -Timeouts, kompakte Android-Snapshots und
Laufzeitdiagnosen für den PostgreSQL-Pool übernommen. Der Hauptbranch wird durch
die Release-Vorbereitung nicht verändert.

Server-/Runner-Pakete werden aus dem markierten Commit gebaut und über den
bestehenden lokalen Paketkanal bereitgestellt. Die Rolle weist Pakete
ohne PostgreSQL-Migrationstool ab, bevor sie die Compose-Konfiguration wechselt.

Vor dem ersten produktiven PostgreSQL-Schreibzugriff kann durch Wiederherstellen
der gesicherten Compose-Datei/des alten Images auf die unveränderte SQLite-Datei
zurückgegangen werden. Nach neuen PostgreSQL-Schreibzugriffen ist die SQLite-Datei
kein aktueller Rückfallstand mehr.

Native Laufzeittests für macOS, Windows und ARM64 sind damit nicht nachgewiesen.

### Ergebnis des produktiven Cutovers

- Lokaler Tag `v0.2.0`: Commit `e825d0a3c64c83eac32490eb506d2b39fd582a1c`.
- Verifizierte Server-/Runner-Pakete:
  `/opt/localbox/yoloforgeincoming/local-build-v0.2.0-sP1ZHj2Z`.
- Factory-Image: `local/yoloforge-server:0.2.0-x86_64-746be918b33a`.
- Ansible: `ok=69`, `changed=18`, `unreachable=0`, `failed=0`.
- Factory `0.2.0` healthy; Runner `0.2.0` online und OpenCode ready.
- PostgreSQL 17.10, Factory-Schema 61, externe `DATABASE_URL`;
  keine eingebettete Parallel-Datenbank angelegt.
- 4 Projekte, 129 Tickets und 139 Streams vor/nach dem Wechsel identisch.
  Event-Cursor und PostgreSQL-Zähler nach Wiederanlauf: 41983.
- Public TLS-Health und Ablehnung unauthentifizierter API-Anfragen geprüft.
- Finales, konsistentes SQLite-Backup:
  `/opt/localbox/yoloforge/data/postgres-migration-zj0sk4ov/factory.db`.
- Erster PostgreSQL-Dump (Custom-Format, öffentliches Factory-Schema, ca. 955 MiB):
  `/opt/localbox/yoloforge/backups/factory-v0.2.0-initial.dump`.
  Inhaltsverzeichnis mit `pg_restore --list` erfolgreich gelesen.
- Geschütztes Ansible-Protokoll: `/tmp/factory-v020-rollout.log` auf `rs9tm`.

Die produktiven PostgreSQL-Schreibzugriffe haben begonnen. Ein Zurückschalten
auf die alte SQLite-Datei würde die seit dem Wechsel entstandenen Daten nicht
enthalten. Hauptbranch und öffentliche GitHub-Releases wurden nicht verändert;
der lokale Release-Tag ist die Quelle der auf `rs9tm` installierten Pakete.

## Nachbesserung: Runner-Anmeldung und Git-Synchronisation

Nach dem ersten lokalen Runner-Start zeigte sich ein produktionsdatenabhängiger
Engpass: Die Scheduler-Abfrage nach dem letzten Agent-Command je Stream machte
korrelierte Vollscans und hielt die Schreibsperre über 17 Sekunden. Registrierungen
liefen dadurch in Timeouts. Die online ergänzten Indizes reduzierten die gemessene
Abfrage auf 4,052 ms; der lokale Runner verband sich ohne Journal-Reset.

Release `v0.2.1` (`ededebb`) enthält diese Indizes als Migration 62 und ergänzt
Git im Server-Releaseimage. Es wurde erfolgreich auf `rs9tm` installiert.
Der Migrationstest deckt sowohl ein unverändertes Schema 61 als auch bereits
online angelegte Indizes ab. Ansible meldete `failed=0`.

Die Git-Synchronisation traf zusätzlich auf das 16-MiB-Limit des Container-`/tmp`.
Ansible verwendet nun `/opt/localbox/yoloforge/data/tmp` als privaten,
plattenbasierten temporären Speicher; die allgemeinen Compose-Dateien verwenden
ein eigenes `factory-tmp`-Volume. Ein temporärer 32-MiB-Schreibtest im laufenden
Container bestand. Der Konfigurations-Rollout meldete `changed=3`, `failed=0`.
Die Datenbank wurde dabei nicht erneut importiert, der lokale Runner nicht
zurückgesetzt.

## Event-driven refresh and snapshot reads 0.2.3

Release `v0.2.3` (`0430dc5`) deployed to `rs9tm`, Ansible
`ok=63 changed=11 failed=0`; both runners online with OpenCode ready.
Public desktop calls measured 1.789 / 1.734 s, database work 706–788 ms.
The local GUI binary at `/home/frre/.cache/cargo-target/debug/yoloforge-gui`
was rebuilt but the user's running GUI was not restarted. Its existing
three-second polling therefore remains until restart.

The new GUI batches event notifications for 250 ms, reconciles after stream
reconnection, retries failed snapshots after three seconds and uses a 60-second
safety refresh instead of unconditional three-second polling. Five stateless
startup tests passed. Archive, desktop, persistence and explicit imported-store
tests passed; runner snapshot results match the prior full-snapshot filtering.
All 893 session title rows match the prior query. The standalone schema 64
import verified all 102,124 source rows.

Do not interpret the immediate 1.21% PostgreSQL CPU reading as steady-state:
a later 12-second Docker sample averaged 72.5%, peaking at 153.16%, while the
old GUI remained active. Database load is reduced but not eliminated; reassess
after clients have switched to the event-driven build.

## Idle scheduler load 0.2.4

The GUI's new event mode was active (one desktop snapshot in a minute), but
unchanged Git offers and repeated readiness acknowledgements still woke the
entire scheduler. Readiness timestamps now continue to refresh without waking
orchestration unless the acknowledged commit changes or readiness has expired.
New Git observations still wake it. A regression test covers these cases.
Schema 65 adds a partial memory-candidate index; production queries fell from
115–125 ms to 23–25 ms without changing their predicates.

Release `v0.2.4` (`eae3ef1`) deployed to `rs9tm`, Ansible
`ok=63 changed=11 failed=0`; schema 65, health ready, both runners online with
OpenCode ready. Tests: 64 library, 10 persistence, one scheduler passed.
A 45-second database sample recorded 41 CPU-active backend observations out of
225 sampling instants (multiple backends can contribute per instant).
A subsequent 25-second Docker sample averaged 14.0% PostgreSQL CPU, peak 42.09%,
and 3.5% Factory CPU. Periodic five-second orchestration checks remain enabled;
this is reduced idle load, not a promise of zero CPU.

## Wiederholbare Prüfungen

### Snapshot-Optimierung 0.2.2

Release `v0.2.2` (`26e8160`) wurde auf `rs9tm` installiert; Ansible:
`ok=63 changed=11 failed=0`. Schema 63 enthält den partiellen Index für
fehlgeschlagene Command-Events und eine transaktionale Archiv-Metadatenprojektion.
Alle 50.370 Archivzeilen haben eine zugehörige Metadatenzeile.

Der öffentliche Desktop-Snapshot sank von 10,723 s auf 2,926 / 3,085 s
(weiterhin etwa 6,86 MB Antwort). Serverintern dauert der Desktop-Snapshot
1,77–1,89 s, ohne messbare Pool-Wartezeit. Beide Runner sind online und OpenCode
ist bereit. PostgreSQL zeigte in einer nachfolgenden Momentaufnahme weiterhin
85,51 % CPU; die Optimierung beseitigt nicht sämtliche laufende Datenbanklast.

Verifiziert: 64 Library-, 26 Archiv-, 11 Desktop- und 10 Persistenztests sowie
der explizite Importtest. Der Standalone-Import nach Schema 63 übernahm 102.124
Quellzeilen mit Hashprüfung. Alte und neue Usage-Abfragen lieferten auf den
Produktionsdaten identische Ergebnisse.

```sh
# Ausschließlich eine eigene Testdatenbank verwenden:
TEST_DATABASE_URL=postgresql://... cargo test -p factoryd -p factory-runner --locked
python3 scripts/smoke-foundation.py
DATABASE_URL=postgresql://... python3 scripts/smoke-foundation.py

# Ausschließlich auf einer eigens importierten Kopie:
FACTORY_VERIFY_IMPORTED_STORE=1 DATABASE_URL=postgresql://... \
  cargo test -p factoryd --test imported_store -- --ignored

# Auf rs9tm, ohne Services auszurollen:
cd /opt/install/ansible
ansible-playbook --syntax-check -i inventory.ini playbook.yml
python3 -m unittest discover -s roles/yoloforge/tests
```
