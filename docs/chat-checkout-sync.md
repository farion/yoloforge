# Sofort-Sync abgeschlossener Chat-Umsetzungen

## Ablauf und Zuständigkeit

- Der Chat-Agent arbeitet weiterhin ohne automatische Git-Befehle in der
  dauerhaften Runner-Projektkopie. Es gibt keine zusätzlichen Chat-Worktrees,
  Branchwechsel, Snapshots oder Chat-Reviews.
- Vor Zustellung eines Chat-Prompts registriert der Runner dessen
  Inhaltsbaseline im vorhandenen Journal. Die Registrierung verwendet dieselbe
  `CheckoutLock` wie der bestehende Hintergrund-Sync.
- Der gewöhnliche Journal-Abschluss weckt den vorhandenen Sync-Worker über
  die Projekt-ID aus `workspace_spec`. Das funktioniert auch bei kompakten
  Windows-Pfaden, deren Ordnername nur ein reserviertes Kürzel ist.
  **Der Abschluss- und Antwortpfad führt weder Git-Verarbeitung noch einen
  Sync-Aufruf aus und wartet nicht auf Synchronisierung.**
- Der Worker vergleicht abgeschlossene Turns mit ihrer Baseline. Ein erfolgreicher
  Turn mit Änderungen überspringt die fünfminütige Ruhefrist. Ohne Änderungen
  wird kein Sofortauftrag erzeugt.
- Solange ein anderer Chat im selben Checkout aktiv ist, verschiebt die unter
  `CheckoutLock` ausgewertete Ausführungssperre das Staging lokaler Änderungen
  durch manuelle Aufträge und die Ruhefrist-Automatik. Eingehende Factory-Stände
  dürfen konfliktfrei übernommen werden. Überlappen sie mit lokalen Änderungen,
  wartet der Sync, ohne Änderungen zu stagen oder zu stashen. Ein neuer Prompt
  kann nicht zwischen dieser Prüfung und der Git-Transaktion starten. Bereits
  laufende Sessions ohne neue Baseline schützen lokale Änderungen ebenfalls.
- Die bestehende Sperre umfasst eine dauerhaft gespeicherte Ressourcenbelegung
  durch Runner-Journale. Damit respektiert auch ein Desktop-Sync desselben
  registrierten Pfades aktive Chats. Ein Runner-Neustart gibt fremde bzw.
  noch laufende Arbeit nicht frei. Jeder Runner gleicht nur seine eigene
  Belegung mit seinem Journal ab; die native Dateisystemüberwachung weckt
  wartende Worker bei Belegungsänderungen ohne Polling.
- Nach Freigabe übernimmt ausschließlich die bestehende Checkout-Pipeline:
  Änderungen und neue Dateien committen, native Git-Objekte übertragen,
  Factory-Integration einreichen und den integrierten Stand rücksynchronisieren.
  Änderungen paralleler Chats werden nicht über eigene Exportverfahren isoliert.
- Die eigenständige Fünf-Minuten-Automatik bleibt erhalten. Unveränderte
  Beobachtungen verlängern ihre gespeicherte Frist nicht.

## Wiederanlauf und Fehler

Das Runner-Journal (Schema 40) speichert Baseline, Inhaltsvergleich und den
einmalig gebundenen eingereichten Commit je Command. Die Ausführungsidentität
und der Checkout-Pfad stammen aus `agent_executions`, nicht aus einer zweiten
Pfadzuordnung. Unterbrochene Übertragungen und verlorene HTTP-Antworten bleiben
automatisch wiederholbar; spätere Turns binden ältere Übernahmebestätigungen
nicht an einen anderen Commit.
Nach dem Upload hinzukommende Änderungen behalten ihre eigene Ruhefrist;
sie werden nicht durch den alten Chat-Auftrag erneut sofort committet.
Ist derselbe Commit bereits durch einen anderen Runner integriert oder liegt
nach einer Wiederholung bereits das Integrationsergebnis vor, gilt auch diese
Factory-Integration als Inhaltszuordnung; die lokale Übernahmebestätigung
bleibt zusätzlich erforderlich.

Runner und Desktop verwenden ihre vorhandenen Worker mit gezielten
Wiederholungsfristen für technische Fehler. Auch fehlgeschlagene Desktop-
Übernahmeberichte werden ohne weiteres GUI-Ereignis erneut zugestellt.
Gesunde, untätige Worker bleiben ereignisgesteuert.
Auch die Git-Vorabprüfung eingehender Änderungen (`read-tree --dry-run`) benötigt
die Indexsperre. Sie nutzt dieselbe sichere Wiederherstellung verwaister
Sperrdateien wie der anschließende Fast-forward; aktive Sperren bleiben erhalten.

## Status und tatsächliche lokale Übernahme

Factory-Schema 197 ergänzt Command-bezogene Sync-Zuordnungen und
Übernahmebestätigungen je Desktop und registriertem Pfad. Der Status ist Teil
der vorhandenen Chat-Leseansicht; die Fußzeile löst keine zusätzliche
Statusabfrage oder externe Git-Berechnung aus.

- Blau: Synchronisierung läuft bzw. wartet auf Integration oder lokale Zustellung.
- Grün: Die Factory hat integriert und alle betreffenden registrierten Kopien
  haben den Factory-Stand tatsächlich fehlerfrei ausgecheckt und bestätigt.
- Rot: Synchronisierung fehlgeschlagen, mit der gemeldeten konkreten Ursache.

Technische Git-Fehler der Factory-Integration nutzen die vorhandene
Fehlerdarstellung aus ihrem Git-Journal. Normale Checkout-Sperrkonkurrenz ist
ein Wartezustand und kein Synchronisierungsfehler.

Cache-Bereitschaft, Agentenabschluss und ein lediglich hochgeladener Commit
reichen niemals für Grün. Bestätigungen sind an den registrierten Pfad
gebunden; ein anderer Pfad erbt sie nicht. Ohne registrierte lokale Kopie kann
der Status nicht „Lokal verfügbar“ werden. Offline-Kopien warten auf ihren
automatischen Wiederanschluss.

Desktop und Android zeigen diesen Status unabhängig von Agentenaktivität im
Chatfuß. Die Fehlerursache bleibt im Desktop-Tooltip bzw. im Android-Text
erhalten. Die iOS-App ist noch nicht implementiert; die entsprechende
Darstellungspflicht gilt erst mit diesem Client.

## Lokaler Git-Transport

Registrierte Pfade und der Runner-Checkout dienen als lokale Transporthinweise.
Ist der exakte Factory-bestätigte Commit dort bereits vorhanden, wird er mit
nativem `git fetch` lokal übernommen. Andernfalls bleibt der vorhandene
Factory-Git-Remote zuständig. Auch die Runner-Cache-Aktualisierung nutzt diesen
Weg. Es werden weder Tags noch Nutzerbranches oder Arbeitsdateien durch den
Objekttransfer verändert. Netzwerk-UNC-Pfade werden nicht als lokale Quellen
verwendet; lokale Quellen autorisieren keine Integration.

## Regressionen

Die datenbank-/dienstfreien Tests decken unter anderem den realen Worker-
Wachruf nach Chatabschluss, neue Dateien, unterlassene Conversation-only-
Trigger, parallele Chat-Sperren, fortbestehende Ruhefristen, Wiederanlauf,
Commit-Bindung bei verlorenen Antworten, lokale Nutzeränderungen, direkten
Git-Transport, automatische Berichtsneuversuche und beide Fußzeilen ab.
Die Factory-Datenbankmigration und historische Wire-Verträge sind zusätzlich
durch die bestehenden zustandslosen Schema-/Quellvertragsprüfungen abgesichert.

## Reviewhinweis zur Testnachbesserung

Die 14 zuvor fehlgeschlagenen datenbankfreien Servertests sind repariert:
Quellvertragsprüfungen normalisieren CRLF, ausgelagerte Quellen und die
aktuellen Spalten-/Presence-Verträge werden korrekt geprüft. Windows fordert
beim Einschränken einer Datei nur dann einen Eigentümerwechsel an, wenn sich
der Eigentümer tatsächlich ändert. Ein eigener Regressionstest entzieht
`WRITE_OWNER` und prüft weiterhin private ACLs und unveränderte Dateiinhalte.

Der ursprüngliche Langpfadtest setzte Unterstützung langer Dateipfade mit
Unterstützung eines überlangen Repository-Stamms gleich. Git for Windows
liest `core.longpaths` erst nach der Repository-Erkennung; die Einstellung
kann deshalb diese Erkennung selbst nicht freischalten
([Git-for-Windows #3372](https://github.com/git-for-windows/git/issues/3372)).
Mit Git 2.56.1.windows.2 scheitert schon der direkte Aufruf
`git -c core.longpaths=true -C <überlanger Stamm> version`.

Die korrigierte Prüfung verwendet diesen direkten Git-Aufruf als unabhängige
Fähigkeitsprüfung. Unterstützt Git den Stamm, müssen Initialisierung, Commit
und Graph-Reparatur weiterhin erfolgreich sein. Andernfalls akzeptiert der
Test ausschließlich die konkrete native Windows-Pfadgrenze und prüft, dass
Initialisierung und Import keine Metadaten oder Nutzerdateien verändern.
Ein zusätzlicher, stets positiver Test committet Dateipfade mit mehr als
300 Zeichen und prüft die Graph-Reparatur bei gestagten, ungestagten und neuen
Dateien einschließlich unverändertem Index und Branch. Keine Prüfung wird
übersprungen. Eine Unterstützung überlanger Windows-Repository-Stämme wird
nicht behauptet; weder Alias noch zusätzliche Git-Laufzeit wurden integriert.

Nachprüfung: sämtliche 51 Plattformtests bestanden, keine Fehler oder
übersprungenen Tests; Preflight bestanden. Der vorherige Server-Prüfstand
bleibt bei 551 bestandenen datenbankfreien Tests.
