# Projekt-Sync: Implementierungs- und Prüfbericht

Stand: 2026-12-30. Änderungen ausschließlich im zugewiesenen Worktree;
kein Commit, Push, Merge, Branchwechsel, Tag-Eingriff oder Deployment.

## Umsetzung

- Factory: faire Warteschlange mit vier unabhängigen Projektjobs. Fehler werden
  mit gestaffeltem Backoff erneut verarbeitet; erfolgreiche Teilschritte bleiben
  erledigt. Ereignisse während laufender Arbeit bleiben vorgemerkt.
- Runner: getrennte Lanes für Cache, dauerhaften Checkout und jedes persönliche
  Tracking-Ziel. Externe Quellen haben ein eigenes Parallelitätsbudget. Datei-
  und Factory-Ereignisse wecken nur betroffene Ziele; Wiederverbindung gleicht
  die Ziele erneut ab, ohne ihre laufende Verarbeitung abzubrechen.
- Desktop: unabhängige Kopien-Worker mit wiederherstellbaren Watchern und
  wiederholter Statuszustellung. Konfigurationsänderungen starten unveränderte
  Worker nicht neu.
- Git: vorhandene native Transporte und persistente Projekt-Caches. Bereits
  geholte externe Objekte bleiben erhalten. Inhaltsprüfungen verwenden die
  vorhandene Porcelain-Dateiliste statt zusätzlicher Namensabfragen.
- Checkout-Pipeline: blockierende Git-/Ruhefrist-Arbeit läuft außerhalb der
  Async-Ausführungsthreads. Laufende Schreibschritte behalten ihre Sperre bei
  Abbruch des aufrufenden Futures. Prozessgruppen und begrenzte Warteschritte
  beenden auch Git-Helfer. Linux-PDEATHSIG wird nur mit einem bis zum Prozessende
  lebenden synchronen Wartethread verwendet.
- Wiederanlauf: Commit-IDs, Git-Quittungsrefs, bestehende Ruhefristdateien,
  Factory-Integrationen und gespeicherte Runner-Aufträge bleiben die Quellen.
  Manuelle Desktop-Aufträge markieren die bestehende Ruhefrist als abgelaufen.
  Die Integrationsidentität bleibt `(project_id, source, oid)`; wiederholte
  Einreichungen lesen vorhandene Quittungen vor einem erneuten Git-Import.
- Desktop/Android: Verbindungswarten blau mit ruhender Uhr, konkrete Fehler rot,
  keine laufende Sync-Anzeige für Offline-Runner. Schrittprotokolle erfassen
  Projekt, Operation und Laufzeit.

Es wurden keine Sync-Datenbank und kein Ersatz für Git eingeführt.
TLS-Zertifikatsprüfung bleibt aktiv. TLS-Recordabbrüche werden wiederholt;
die außerhalb des HTTP-Listeners von `factoryd` liegende TLS-Terminierung
wurde nicht verändert.

## Ausgeführte Prüfungen

Alle Prüfungen ohne Testdatenbank oder gestarteten Factory-Dienst. Wire-Tests
verwenden lokale HTTP-Fixtures und echte Git-Prozesse in temporären Repositories.
Toolchains, Build-Ausgaben und Logs liegen außerhalb des Worktrees.

| Prüfung | Ergebnis |
|---|---|
| `cargo check --locked -p factory-runner -p factoryd -p factory-gui --all-targets` | bestanden, ohne Compiler-Warnungen |
| Platform-/Protocol-Libtests | 145 bestanden |
| Runner `project_sync` ohne die zwei vorhandenen PostgreSQL-Fixtures | 30 bestanden |
| Runner `connected_sync` | 4 bestanden |
| Runner `heartbeat::tests` | 16 bestanden |
| Desktop `local_sync` | 11 bestanden |
| Desktop `project_sync_view` | 42 bestanden |
| Android `ProjectSyncTest` | 17 bestanden, Build ohne Warnungen |
| Factory `sync_background::tests` | 2 bestanden |
| Factory-Libtests `stateless_` nach Strukturtest-Korrektur | 551 bestanden, keine Fehler |
| `python3 scripts/preflight.py` | bestanden |
| `python3 scripts/preflight.py --scope source` | bestanden |
| `git diff --check` | bestanden |

Die Ausfalltests decken sieben Abbruchgrenzen rund um Statusmeldung,
Objektübertragung, Integrationsannahme und Auftragsquittierung ab. Sie prüfen
erhaltene Arbeitsdateien, genau einen lokalen Commit, stabile Integrations-
identität und keine erneute Übertragung bereits empfangener Objekte. Weitere
Tests prüfen verlorene Antworten, erhaltene Ruhefristen, spätere lokale Edits,
blockierte Prozesse, Watcher-Wiederanlauf, eine blockierte externe TLS-Verbindung,
gleichzeitige gesunde/beschädigte Ziele und Konfigurationsänderungen während
einer laufenden Statuszustellung.

## Nacharbeit der drei Strukturtests

Der erste zusätzliche Factory-Gesamtlauf hatte 548 bestandene und drei
fehlgeschlagene Tests. Der Abgleich mit den aktuellen Produktionspfaden
bestätigte veraltete Struktur-Erwartungen; Produktionskorrekturen waren dafür
nicht erforderlich. Die Tests wurden ohne Abschaltung oder Überspringen
gezielt korrigiert und verstärkt:

1. `stateless_command_profiles_and_skill_selection_have_explicit_scalar_storage`:
   prüft jetzt die vollständige geordnete Liste der 28 expliziten Spalten
   einschließlich `reasoning_variant` sowie die 28 SQL-Platzhalter und deren
   Verwendung im INSERT. Dies ersetzt die veraltete reine Anzahlprüfung auf 27.
2. `stateless_runner_connection_has_a_closed_boolean_contract`:
   prüft den tatsächlichen Produzenten `depart_runner` und dessen boolesches
   `false`-Event, statt eine nicht mehr existierende Verwendung von `online`
   zu suchen. Zusätzlich sind Generationen-Fencing, der frühe Rücksprung für
   veraltete Meldungen und die Reihenfolge Event → Commit → Scheduler-Wakeup
   abgesichert. Boolean-Roundtrips und Ablehnung von Nicht-Boolean-Werten bleiben
   unverändert erhalten.
3. `stateless_revision_is_captured_before_the_snapshot_not_after_it`:
   folgt jetzt der vorhandenen Moduleinbindung zu `models/claude_catalog.rs`.
   Die Bedingung `changed || ready_changed` bleibt verbindlich. Zusätzlich wird
   geprüft, dass der Inbox-Wakeup innerhalb der Transaktion vorbereitet und der
   Scheduler erst nach dem Commit benachrichtigt wird. Alle bisherigen Prüfungen
   der Snapshot-Revision und anderer Wakeup-Produzenten bleiben erhalten.

Erneut ausgeführt:
`cargo test --locked -p factoryd --lib stateless_` — **551 bestanden,
keine Fehler**. Die betroffenen Produktionsdateien blieben unverändert.
Nächster Factory-Schritt ist Review der vervollständigten Änderungen.
