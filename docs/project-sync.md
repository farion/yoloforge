# Gemeinsamer Git-Projektstand

## Projektansicht „Synchronisierung“

Sync verteilt Git-Stände unabhängig von der Codequalität. Lokale Änderungen,
Chat-Checkouts, manuelle Einreichungen, externe Quellen und automatische
Konfliktlösungen im Sync starten keine Projektvalidierung. Git-Fehler, fehlende
Verbindungen und konkurrierende Schreibvorgänge können die Übernahme verzögern;
lokale Arbeit muss dabei erhalten bleiben. Ein erfolgreicher Abgleich sagt
nichts über den Ausgang von Tests aus.

Der Toggle-Button **Live-CLI** rechts oben im Header zeigt die letzten Ausgabezeilen
und einen aufklappbaren Verlauf mit Gerätefilter. Der aktive Button ist hervorgehoben;
die Einstellung bleibt lokal gespeichert. Commitmeldungen lokaler Kopien und Runner
verwenden dieselbe jeweilige Statusfarbe, bei erfolgreichem Abgleich also Grün.
Die Anzeige liest mit; sie führt keine Befehle aus.
Die Factory sammelt die Ausgabe von Factory, Runnern und Desktop-Kopien je
Projekt in Empfangsreihenfolge. Der Zeitstempel bezeichnet den Eingang bei
der Factory. Die Clients lesen ab ihrer letzten Position über
`GET /v1/projects/{id}/sync-cli?after=…`. Diese Abfrage löst keine Sync-Arbeit
aus. Nach 12 Sekunden ohne neue Zeilen endet die Anfrage mit dem gleichen Cursor.

Der Live-Verlauf liegt im Arbeitsspeicher (je Projekt höchstens 2.048 Zeilen
und 512 KiB Text, bis zu 128 Projekte, 30 Minuten ab letztem Zugriff).
Nach einem Neustart oder bei einer Lücke im Puffer wird der noch verfügbare
Verlauf mit `truncated` geliefert. Geheime Werte und Binärdaten gehören nicht
in die Anzeige. Das dauerhafte Git-Journal der Factory bleibt separat erhalten.

Der letzte Menüpunkt jedes Projekts zeigt den Syncstatus unabhängig von der
geöffneten Ansicht. Desktop und Android lesen ihn über
`GET /v1/projects/{id}/sync-status`, nicht über Intent- oder Session-Ansichten.
`delays` ordnet den Grund einer Verzögerung der tatsächlichen Einreichung
(`integration`) und ihrer Quelle (`source`) zu. Gibt es einen verursachenden
Auftrag oder einen geplanten Wiederholungszeitpunkt, liefert die Factory
`command` bzw. `retry_at_ms` mit. Die Anzeige benötigt dafür weder den
Live-CLI-Schalter noch zusätzliche Abfragen pro Gerät.
Die Desktop-Tableiste liest die Ausführungsaktivität ihrer offenen Sessions
separat über `POST /v1/desktop/tab-activity`. Der grüne Haken setzt einen bestätigten Factory-Stand,
aktuelle Checkout-Bestätigungen der Online-Runner und keine offenen Abgleiche
bei den aktiven Desktop-Kopien voraus. Ein beobachteter Commit allein genügt
nicht. Der Menüeintrag bleibt einzeilig. Laufende Abgleiche erscheinen als
blaues, drehendes Zahnrad. Eingereihte Reparaturen warten gelb auf den
Runner-Start, konkrete Syncfehler erscheinen rot, erforderliche Nutzeraktionen
lila. Ohne gemeldete Aktivität wird keine laufende Verarbeitung behauptet.

### Ereignisgesteuerte Verarbeitung in `factoryd`

Projektänderungen, Quell- und Checkout-Meldungen, Setup, Pause/Fortsetzen und
explizite Wiederholungen der Merger-Vorbereitung lösen die zentrale Verarbeitung
aus. Die Benachrichtigung erfolgt erst nach erfolgreichem Transaktionsabschluss;
Rollback und reine Leseanfragen starten keine Arbeit. Pro Projekt werden
gleichzeitig eingehende Ereignisse zusammengefasst. Ereignisse während eines
Laufs bleiben für den nächsten Durchlauf vorgemerkt.

Beim Start prüft `factoryd` einmal alle aktiven Projekte. Danach starten nur
Projekt-Ereignisse und gezielte Wiederholungen fehlgeschlagener Schritte Arbeit.
Bis zu vier Projekte laufen unabhängig parallel; ein Projekt läuft nie doppelt.
Erfolgreiche Teilschritte bleiben bei einer Wiederholung erledigt. Ein neues
Projekt-Ereignis berücksichtigt dagegen die neuen Eingaben vollständig.
Unveränderte erfolgreiche Git-Abstände werden anhand von Projekt, Factory-Head
und Commit wiederverwendet. Fehlgeschlagene Abfragen werden automatisch erneut
ausgeführt; ihre konkrete Git-Fehlermeldung bleibt sichtbar.
Nur während einer tatsächlichen Abfrage zeigen Desktop und Android
„Berechne Git-Abstand“, andernfalls Ergebnis, Fehler oder
„Kein Git-Abstand vorhanden“.

Runner und lokale Desktop-Kopien prüfen ebenfalls nicht mehr im Zwei- oder
Fünf-Sekunden-Takt. Ein Verbindungsaufbau startet die Erstprüfung; danach lösen
bestätigte Factory-Änderungen und native Dateisystemmeldungen neue Arbeit aus.
Verknüpfte Git-Worktrees beobachten auch ihr tatsächliches Git-Verzeichnis und
die gemeinsamen Branch-Referenzen. Lesezugriffe, Objektdateien, Git-Logs,
Indexaktualisierungen und eigene Factory-Tracking-Refs sind keine Auslöser.
Ein abgeschlossener lokaler Einreichungsauftrag weckt den zuvor durch dessen
Checkout-Sperre blockierten Abgleich explizit.

`GET /v1/sync-events` beziehungsweise
`GET /v1/runners/{id}/sync-events` liefern einen Änderungscursor. Transport-
Keepalives mit unverändertem Cursor erneuern ausschließlich die Verbindung,
nicht die Git-Prüfung. Checkout-Statusmeldungen lösen keine Rückkopplung zu
erneuten Client-Prüfungen aus. Ein bestätigter Runner-Commit bleibt innerhalb
seiner Registrierung gültig; eine neue Registrierung verwirft alte Quittungen.
Fehlgeschlagene Runner-Syncversuche werden bei bestehender Heartbeat-Verbindung
automatisch erneut gestartet. Ein fehlender Sync-Endpunkt nennt das erforderliche
Factory-Update; sobald dieses verfügbar ist, setzt der Runner den Abgleich fort.
Ein fehlender Command oder eine fehlende Route erneuert keine Runner-Registrierung.
Die Anwesenheit eines Desktop-Abonnenten bleibt von seinen Git-Prüfungen
getrennt, damit ein ruhender, verbundener Checkout nicht nach 30 Sekunden
fälschlich als offline erscheint.

Allgemeine Integrator-Aufträge, deren Vorbereitung und freie Prompts sind kein
Git-Projektabgleich. Ihre Aktivität und Blocker bleiben in der Integrator-Ansicht
sichtbar, beeinflussen aber weder Syncnavigation noch Gesamtstatus oder
Factory-Kachel. Das Backend leitet `integration` ausschließlich aus noch nicht
übernommenen Integrationskandidaten ab; allgemeine Aufträge stehen separat in
`integrator`. Beide sind reine Lesemodelle aus den bestehenden relationalen
Quellen, keine zusätzlich gespeicherten Zustände.

Eine ausstehende Sync-Einreichung einschließlich ihrer Konfliktreparatur
bleibt bis zur Übernahme sync-relevant. Identische sichtbare
Commitwerte ersetzen diese Bestätigung nicht. Geladene Verlaufseinträge
bestimmen weder Statusfarbe noch Syncanimation: Dafür zählt die aktuelle
Statusantwort. Tatsächlicher Checkout-Abgleich, Rückstände und konkrete
Syncblocker bleiben unabhängig von allgemeiner Integrator-Arbeit sichtbar.

Die Projektvalidierung gehört zum Intent. Nach Review und Zusammenführung
wird das erste fertige Merge-Ergebnis höchstens einmal pro Intent geprüft.
Währenddessen darf der Sync den gemeinsamen Stand weiterführen. Ist die Basis
inzwischen weitergelaufen, führt die Factory die Änderungen erneut zusammen.
Auch nach einer automatischen Reparatur startet kein zweiter Prüflauf.
Das Prüfprotokoll bezieht sich ausschließlich auf den tatsächlich geprüften
Commit. Die Übernahme in `main` kann daher einen anderen Commit nennen.
Der Intent muss für seinen Abschluss nicht auf die Verteilung an Geräte warten.

Nach einem erfolgreichen lokalen Upload meldet die Desktop-Kopie wartend statt
laufend. Ein bereits quittierter, sauberer Commit vor dem Factory-Stand löst
keinen erneuten Transfer aus. Neue lokale Änderungen sowie neuere oder
abgezweigte Factory-Stände werden weiterhin normal verarbeitet.

Nach einem Fehler der Desktop-Kopie bleibt der konkrete Fehler auch während
automatischer Wiederholungen sichtbar. Erst das nächste Ergebnis ersetzt ihn.
Eine belegte Checkout-Sperre oder eine vorübergehende Verbindungsstörung
löscht den Fehler nicht.

Die Kacheln stehen mit einheitlichem Abstand unter den Textüberschriften
**Factory → Lokale Kopien → Runner**.
Rechts steht der gemeldete Commit. Die Factory ist der Referenzstand; für
Kopien zählt die Factory die Commits beider Seiten in ihrer Git-Historie.
Vorausliegende oder abgezweigte Stände werden nicht als bloßer Rückstand
angezeigt. Fehlt der Factory ein Commit-Objekt, bleibt der Commit sichtbar,
aber ohne geschätzten Abstand. Die Runner-Kachel zeigt die IP und, falls
gemeldet, den Checkout-Pfad. Anklicken öffnet die normalen Runner-Details.
Arbeitskopie und Registrierung werden anhand der Runner-ID in genau einer
Kachel zusammengeführt. Sie zeigt IP und Checkout-Pfad, Fehler beider Quellen
sowie die Integrations- und Reparaturaktionen. Ein alter Checkout-Name erzeugt
keinen zweiten Runner-Eintrag.

Offline-Runner mit offenen Reparaturen und Desktop-Kopien ohne Statusmeldung
in den letzten 30 Sekunden bleiben in den Details sichtbar. Sie verhindern
nicht den grünen Haken für die aktiven Teilnehmer. Sobald sie wieder melden,
zählt ihr aktueller Status wieder zum Projektstatus.

Ein Heartbeat-Verbindungsverlust beendet keine laufende Sync-Aufgabe. Cache,
Runner-Checkout und persönliche Tracking-Ziele besitzen eigene ereignisgesteuerte
Lanes, Watcher, Ruhefristen und Wiederholungen. Vier faire Ausführungsslots
begrenzen die interne Parallelität. Ein defekter Watcher wird nur für sein Ziel
neu aufgebaut; der anschließende Abgleich fängt währenddessen verpasste Ereignisse auf.
Desktop-Kopien sind ebenfalls unabhängig. Das Hinzufügen oder Ändern einer Kopie
beendet keine Aufgabe einer unveränderten Kopie.

Fehlerwiederholungen verwenden 1, 2, 5, 10, 30 und maximal 60 Sekunden mit
zeitlicher Streuung. Gesunde, ruhende Checkouts werden dabei nicht erneut
vollständig geprüft. Externe Git-Quellen haben vier separate Slots und eigene
Wiederholungen; ein langsamer Remote blockiert keine interne Lane. Ein
erfolgreicher externer Abgleich prüft nur diese Quelle nach 60 Sekunden erneut.
Bereits geholte externe Objekte bleiben im bestehenden Projekt-Cache.

Git-Prozesse haben begrenzte Laufzeiten und eigene Prozessgruppen. Abbruch
beendet auch ihre Helfer. Native Client-Transfers verwenden einen synchronen
Wartethread, sodass Linux-PDEATHSIG an dessen Lebensdauer gebunden bleibt statt
an einen austauschbaren Async-Runtime-Thread. Noch laufende blockierende
Checkout-Schreibschritte halten ihre Checkout-Sperre auch bei Async-Abbruch.
Nach erfolgreichem Heartbeat wird ohne alte Wartefrist der aktuelle
Factory-Stand neu abgefragt. Desktop und Android zeigen am Offline-Runner
„Synchronisation wartet auf Runner-Verbindung“. Andere Online-Runner und
die zentrale Integration bleiben davon unabhängig.

Manuelle Desktop-Aufträge verwenden zusätzlich die vorhandene Git-Ruhefristdatei
mit abgelaufener Frist; ein Neustart nach Commit, aber vor erfolgreicher Einreichung
wartet deshalb nicht erneut fünf Minuten. Neue Inhalte nach erfolgreicher
Einreichung erhalten wieder ihre eigene volle Ruhefrist. Die Factory dedupliziert
über `(project_id, source, oid)`; verlorene Antworten lesen die bestehende
Integration, bevor erneut Git-Importarbeit gestartet wird. Git-Refs und vorhandene
Factory-Aufträge bleiben die dauerhaften Quellen, ohne zweite Sync-Datenbank.

Fehlgeschlagene Statuszustellungen werden automatisch nachgeholt. Transiente
Transportfehler werden nicht als Fehler sämtlicher Projekte gespeichert.
Desktop und Android zeigen Verbindungswarten blau mit ruhender Uhr; offline
gemeldete Runner können keine laufende Sync-Anzeige behalten. Technische
Schrittprotokolle enthalten Projekt, Operation und Laufzeit.

TLS-Zertifikatsprüfung bleibt eingeschaltet. TLS-Recordfehler wie
`cannot decrypt peer's message` werden als unterbrochener Transport behandelt,
nicht als beschädigtes Repository. `factoryd` selbst stellt den HTTP-Listener
bereit; die vorgelagerte HTTPS-Terminierung wird durch diese Änderungen nicht
umkonfiguriert. Wiederholungen erhöhen keine Factory-Request-Timeouts.

„Factory-Stand übernehmen“ speichert für dauerhafte Runner-Projekt-Checkouts
einen Auftrag im gemeinsamen Hintergrund-Sync (`runner-checkout-sync-v1`).
Der manuelle Auftrag überspringt die Ruhefrist, nicht den Schutz lokaler Arbeit:
Lokale Änderungen und unveröffentlichte Commits gehen durch die vorhandene
Integration. Branch, Index und Arbeitsdateien werden nicht durch Reset, Clean,
einen frischen Clone oder automatische Entwurfsicherungen ersetzt.
Offline-Runner holen den gespeicherten Auftrag nach der Wiederverbindung ab.
Wiederholte Anfragen verlieren keinen offenen Auftrag.

Die gesonderte Cache-Reparatur (`project-sync-repair-v1`) gleicht den bestätigten
Runner-Cache ab. Ihre Quittung ist keine Bestätigung, dass der dauerhafte
Projekt-Checkout bereits aktualisiert wurde.

### Automatische Reparatur beschädigter Runner-Checkouts

- Git-Objektfehler werden von Netzwerk-, Berechtigungs- und Sperrfehlern getrennt.
  Windows-Git-Aufrufe aktivieren lange Pfade pro Prozess.
- Beschädigte Commit-Graphs werden mit `git commit-graph write --split=replace`
  neu aufgebaut und anschließend geprüft. Bei fehlenden Objekten lädt der
  vorhandene Smart-HTTP-Transport sie mit `git fetch --refetch` nach; er vertraut
  dabei nicht auf die Objektverhandlung des beschädigten Bestands.
- Bleibt die Objektreparatur erfolglos oder verhindert beschädigtes Git-Metadatum
  schon das Öffnen des Checkouts, wird ein dauerhafter Integrator-Auftrag für den
  **betroffenen Runner** eingereiht (`runner-checkout-repair-v1`), nicht für einen
  isolierten Factory-Checkout. Der Integrator kann auch bei defektem HEAD starten.
- Währenddessen pausiert der normale Sync dieses Runner-Projekts. Andere Projekte
  und Runner arbeiten weiter. Ein fehlgeschlagener Versuch wird mit seiner
  Diagnose und zeitlichem Abstand automatisch fortgesetzt. Die Fehlergeneration
  verhindert, dass ein alter Erfolg einen neu gemeldeten Fehler erledigt.
- Ein Integrator-Erfolg wird erst nach Git-Status-, Objekt- und Commit-Graph-Prüfung
  angenommen. Lokale Änderungen dürfen dabei weiterhin vorhanden sein; ihre
  Integration übernimmt danach wieder der normale Hintergrund-Sync. Fehlende
  ausschließlich lokale Objekte werden nicht durch einen erfundenen Basiscommit
  oder das Verwerfen lokaler Arbeit ersetzt.

## Gemeinsamer Projektstand

`factoryd` hält je Projekt einen bestätigten Commit des Basisbranches und
bewahrt beobachtete Commits in einem Bare Repository neben der SQLite-Datei
auf. **Das Verzeichnis `<SQLite-Datei>.project-sync/` gehört zur
Datensicherung der Factory.** `factoryd` und die Runner benötigen Git.

- Runner beobachten konfigurierte Projektordner, bisherige lokale Spiegel und
  Factory-Merges im Hintergrund. Externe HTTPS- und SSH-Quellen werden separat
  lesend abgefragt. Die Synchronisierung führt keinen Push und keinen Tag aus.
- Jeder Online-Runner mit bestätigtem lokalem Commit und erfolgreich
  angeglichenen Projektordnern kann neue Intents
  übernehmen. Der Scheduler bevorzugt bei mehreren geeigneten Runnern den
  weniger ausgelasteten. Auf andere Runner muss er nicht warten. Projektpfade
  sind Quellen oder optionale Checkouts, keine Ausführungsmodi.
- Ein Worktree startet auf dem bestätigten Commit, nicht auf der momentanen
  Spitze eines lokalen Branches. Laufende Intents und ihre Worktrees bleiben
  beim bisherigen Runner. Die Synchronisierung überträgt weder offene Änderungen
  noch Intent-Branches.
- Auseinanderlaufende, konfliktfrei zusammenführbare Basisbranches werden
  serverseitig automatisch gemergt; alle ursprünglichen Commits bleiben erhalten.
  Online-Runner gleichen ihren Cache, bisherige Factory-Repositories und
  konfigurierte Projektordner anschließend per Fast-forward an. Offline-Runner
  holen nach der Wiederverbindung auf. Externe Git-Remotes werden weiterhin
  nicht automatisch beschrieben.
- Eine Veröffentlichung wird erst bestätigt, wenn ihr Commit im gemeinsamen
  Factory-Basisbranch enthalten ist, nicht schon nach dem Schreiben eines
  runnerprivaten Branches. Diese Bestätigung behauptet nicht, dass Offline-Runner
  bereits aufgeholt hätten.
- Der Sync wird erst **nach** dem geprüften Checkout-Abgleich quittiert.
  Lokale Entwürfe, fehlende Projektordner und Git-Dateikonflikte werden nicht
  überschrieben oder nur ins Log geschrieben: Der Runner meldet den Blocker an
  die Factory, die Projektsynchronisierung zeigt ihn auch bei vorhandenem älteren Basiscommit.
  Nach dem Beheben wird automatisch erneut synchronisiert.
- Die Runner-Kacheln unter **Infrastruktur** zeigen, für wie viele Projekte
  der Runner den aktuellen Basiscommit noch nicht bestätigt hat. Gezählt
  werden Projekte, nicht Commits oder Intents. Der Header zeigt den Status
  über alle angezeigten Runner: dunkler Punkt ohne bestätigten Abgleich,
  blaues Quadrat bei aktuellem Stand, Farbwechsel während eines gemeldeten
  Abgleichs. Ein Offline-Runner zählt nicht als aktuell bestätigt.
- Unvereinbare Dateiänderungen bleiben in der Projektsynchronisierung sichtbar und sperren neue
  Intents auf dem alten Stand; bestehende Arbeit wird nicht verworfen.
  Die Konfliktcommits werden zusätzlich als
  `refs/yoloforge/sync-conflicts/<oid>` in die Projektordner übertragen.
  Der Blocker nennt die konkreten `git merge`-Aufrufe: auf den Basisbranch
  wechseln, die Merges einzeln ausführen, Dateikonflikte auflösen und committen.
  Der neue Merge wird automatisch erkannt. Es muss kein unbekannter Git-Hash
  als vermeintlich richtiger Projektstand ausgewählt werden.
  Ein abgewählter lokaler Commit bleibt als `refs/yoloforge/sync-backups/<oid>`
  erhalten, wenn der saubere, unveränderte Checkout automatisch angeglichen
  werden kann. Ansonsten bleibt der Checkout unangetastet.

Server, Runner und Desktop sollten gemeinsam aktualisiert werden. Projekte
wechseln beim ersten Kontakt mit einem synchronisierenden Runner auf den neuen
Pfad. Ältere Runner, die den bestätigten Projektstand nicht quittieren können,
erhalten danach keine neuen synchronisierten Intents. Bestehende Worktrees
werden bei der Umstellung nicht verschoben.

Projekt-Bundles werden beim Upload und Download über temporäre Dateien
gestreamt. Für den Erstimport und den Erstabgleich neuer Runner gibt es keine
Factory-Gesamtgrößengrenze; Server und Runner brauchen ausreichend freien
Speicherplatz für die temporären Bundles und die Git-Objekte. Ein vorgeschalteter
Reverse Proxy darf Uploads nicht auf eine kleinere Größe beschränken.
