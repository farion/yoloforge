# Windows-Ergebniszustellung

## Befund am 19. Dezember 2026

Die produktive Factory auf `rs9tm` wurde ausschließlich lesend geprüft:
Container-Logs, `pg_stat_activity`, Auftragskopf, Bundle-Metadaten und Ereignisse.

- Runner: `b8cdd67b-0611-4e3d-a577-3929e83f24d3` (Windows).
- Auftrag: `e6b9f0a7-b947-4761-84de-124f1528c18b`, `accepted`, Ownership-Epoch `1`.
- Das Bundle ist bereits in `checkpoint_bundles` gespeichert:
  **29.764.311 Bytes**, SHA-256
  `dabfbc0b22f1c56c62703bbc705b696ff1d577c53aa66fb96481619e63f39562`.
- Das Ereignis `checkpoint.bundle` hat Sequenz `162194` und
  `created_unix_ms=1797671350515`.
- Die Runner-Logs zeigen weiterhin Upload-Wiederholungen, abwechselnd mit
  Transportfehler und HTTP 503.

Der bisherige Wiederholungspfad sammelt das gesamte Bundle erneut ein, bevor er
den bereits gespeicherten Beleg zurückgibt. Er belegt dabei denselben einzigen
Upload-Platz wie ein neuer Upload. Der Client verwendet dafür den allgemeinen
HTTP-Client mit fünf Sekunden Gesamtlaufzeit. Außerdem verliert die bisherige
Fehlerdekodierung Servermeldung und `Retry-After`.

Die Datenbankaufnahme zeigte keinen dauerhaft laufenden Bundle-INSERT.
Ein dauerhaft verlorener Semaphore-Platz wird daher nicht als Ursache behauptet.
Die wiederholte Übertragung eines bereits gespeicherten Bundles und die kurze
Client-Frist sind dagegen konkrete Fehler im Zustellungspfad.

## Reparierter Ablauf

1. Authentifizierte Belegabfrage über
   `GET /v1/runners/{runner}/commands/{command}/checkpoint-bundle/receipt`.
   Sie liest nur Metadaten über den reservierten Lesepool und benötigt keinen
   Upload-Platz. Runner, Epoch und unveränderliche Snapshot-Identität werden
   geprüft; ein passender Beleg bleibt auch nach Auftragsabschluss lesbar.
2. Nur ohne Beleg wird das Bundle übertragen, mit dem Bulk-Client und einer
   endlichen, von Steueranfragen getrennten Frist.
3. Der Runner prüft weiterhin Digest und Größe gegen das gespeicherte Ergebnis.
   Erst danach läuft die bestehende Ergebniszustellung mit derselben
   `result_request` weiter. Journal, Bundle und Agentenausführung werden nicht
   zurückgesetzt.
4. Client-Klone teilen eine Zustellsperre und exponentielle Wiederholungsfristen.
   `Retry-After` in Sekunden hat Vorrang vor kürzeren lokalen Fristen.
   Während der Wartezeit wird das lokale Bundle nicht erneut eingelesen.
   Abbruch gibt die lokale Sperre mit Wiederholungsfrist frei.
5. Factory-Empfang ist sowohl gegen Stillstand als auch gegen endloses Tröpfeln
   begrenzt. SQL-Fristen gelten im Upload-Worker selbst; dessen Upload-Platz
   bleibt bis Commit/Rollback reserviert, auch bei verlorener HTTP-Verbindung.
   Empfangsfehler und Datenbankphasen werden protokolliert.

## Abschluss nach Review und Deployment

Factory und Windows-Runner müssen die Reparatur erhalten. Das ist kein
Zurücksetzen des vorhandenen Ergebnisses und erfordert keinen neuen Agentenlauf.
Danach muss der vorhandene Journal-Eintrag automatisch den gespeicherten Beleg
abrufen und sein ursprüngliches Ergebnis melden.

Zu kontrollieren sind `Command … result confirmed` im Windows-Log, der
abgeschlossene Auftragszustand und unveränderte Bundle-Metadaten. Keine
manuellen Ergebnis-INSERTs, Journal-Löschungen oder erneuten Agentenstarts
verwenden. Die Live-Zustellung ist erst nach diesem Deployment abgeschlossen.

## Ausgeführter lokaler Rollout

Auf ausdrücklichen Nutzerauftrag wurde der aktuelle lokale `main`
`9806ecb67304b7ceff4f92bfb0f73e18eecbad19` mit allen acht lokalen Änderungen
als isolierter Buildstand zusammengesetzt. Branches, Tags und vorhandene
Arbeitsdateien blieben unverändert; es gab keinen Push oder Merge.
Der Quellmanifest-Digest ist
`40c9add0deedc90170eff9f8a590d2ac46b0287e93e884ffad402920d41bdde3`.

- Der gesamte Rust-Workspace wurde im Release-Profil erfolgreich gebaut.
- Server- und Linux-Runner-Pakete wurden aus dem kompatiblen Debian-Build
  erstellt und nach dem Entpacken mit `--version` geprüft.
- Android-APK und AAB wurden gebaut, gelintet und mit der vorhandenen,
  gepinnten Signieridentität verifiziert.
- Das Windows-Runner-Paket wurde crosskompiliert; PE-Icon und DLL-Importe
  wurden geprüft. Es wurde hier nicht unter Windows ausgeführt.
- Die Pakete liegen mit geprüften SHA-256-Summen unter
  `rs9tm:/opt/localbox/yoloforgeincoming/local-build-v0.2.103-zWtkYnFy/`.
- Ansible lief erfolgreich: `ok=71`, `changed=11`, `failed=0`,
  `unreachable=0`.
- Die produktive Factory läuft gesund als
  `local/yoloforge-server:0.2.103-x86_64-d1d6176d90d4`.
  Der aktive Server-Runner verwendet
  `/opt/localbox/yoloforge/releases/runner-v0.2.103-x86_64-af93c0e9ce57/factory-runner`.

Die Kontrolle nach diesem Rollout zeigte den ursprünglichen Windows-Auftrag
weiterhin als `accepted`, ohne gespeichertes `command_results`-Ergebnis.
Bundle-Größe, Digest und Ownership-Epoch sind unverändert.
Auf Windows steht deshalb noch die Aktualisierung des Runners mit
`yoloforge-runner-v0.2.103-windows-x86_64.zip` aus. Derselbe Runner muss mit
demselben Journal fortgesetzt werden; kein neuer Agentenlauf und kein
manuelles Eintragen eines Ergebnisses.

## Weiterer Zustellblocker nach dem Upload

Die folgende Kontrolle zeigte einen Fortschritt bis zur eigentlichen
Ergebnisübermittlung: Die Windows-Logs melden jetzt
`Reporting result for command e6b9f0a7-b947-4761-84de-124f1528c18b`
mit HTTP 404 und `ErrorCode::NotFound`, nicht mehr einen Uploadfehler.
Der Auftrag bleibt `accepted`; `command_results` enthält noch keinen Eintrag.

Der zugehörige Chat `6446f7b3-0cef-4dbf-b763-df370c39ae32` hat `deleted=true`.
`direct_by_stream` lieferte diesen Tombstone trotzdem an die Abschlusslogik.
Diese versuchte anschließend, den Chat über den sichtbaren Loader
`load_direct` nachzuladen. Dessen korrekter Filter `NOT d.deleted` lieferte
404; die gemeinsame Transaktion rollte dadurch auch das gespeicherte
Ausführungsergebnis zurück. Der Runner deutete den 404 als verlorene
Registrierung und meldete sich erneut an.

Die zusätzliche Quellkorrektur beschränkt den gemeinsamen Lifecycle-Lookup
auf nicht gelöschte Chats. Erstabschluss und Ergebnis-Replay dürfen dadurch
das originale Kommando abschließen, ohne einen gelöschten Chat nachzuladen
oder dessen Queue fortzusetzen. Der Tombstone und die unveränderlichen
Ergebnisdaten bleiben erhalten. Es wird kein Agent erneut ausgeführt.

Das bereits bereitgestellte Windows-ZIP wurde erneut am vorhandenen Speicherort
verifiziert; es wurde nicht neu gebaut oder erneut ausgerollt:
`8463573418702e3a28ef7ec1fd2a16c7fb6cf3c5183e8cbbc5added1cde68a0f`.
Die zusätzliche Factory-Korrektur ist nicht deployt. Ohne deren Bereitstellung
kann die produktive Ergebniszustellung nicht als abgeschlossen gemeldet werden.

Der gezielte datenbankfreie Regressionstest
`store::workflow_storage::stateless_result_delivery_does_not_reenter_deleted_chat_lifecycle`
bestand im Release-Profil (`1 passed`, `0 failed`).
Der aktuelle `scripts/preflight.py`-Lauf sowie `git diff --check` bestanden.
Der Nutzer hat ausdrücklich die Übergabe dieses Fixes an die Factory gewählt;
ein weiterer Rollout wurde nicht ausgeführt.
