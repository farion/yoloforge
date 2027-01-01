# Intent- und Chatstatistik: Datenfluss und Messgrenzen

## Vorberechnete Daten

`GET /v1/tickets/{id}/statistics` und
`GET /v1/directs/{id}/statistics` lesen ausschließlich
`statistics_scopes` und `statistics_totals`. Der Dialog startet weder eine
Nachberechnung noch OpenCode-, Status- oder Git-Abfragen. Beide Clients laden
nach einem `statistics.updated`-Ereignis erneut diese vorberechneten Daten.
Geschlossene Dialoge lösen keine Statistik-Requests aus.

Die Projektion hat Version 2, die Dateitypzuordnung Version 1. Dezimalwerte
werden im Transport als Strings erhalten; fehlende Werte sind von gemessenen
Nullwerten unterscheidbar.

## Kompakte Statistikansicht

Desktop und Android zeigen dieselben sechs Kategorien ohne aufklappbare Details:
Tokens, Zeit, Nettoänderungen, Tool-Aufrufe, Ablauf und Prompts. Nur gelesene
Cache-Tokens werden separat angezeigt. Der vorhandene Token-Gesamtwert enthält
weiterhin alle gemeldeten Komponenten, einschließlich Reasoning und Cache-Schreiben.
LLM und Tools zeigen ausschließlich ihre summierten Dauern. Zahlen sind lokalisiert,
Zeiten verwenden `HH:MM:SS` ohne Tagesumbruch; fehlende Werte erscheinen als `–`.
Erklärungen sind per Tooltip beziehungsweise Antippen erreichbar.

Die vorhandene Projektion enthält keine kategorienübergreifende Intervallvereinigung.
Deshalb erscheint die Gesamtzeit als `–`: Weder die Summe paralleler LLM-/Tool-Dauern
noch die Addition getrennt vereinigter Aktiv-/Wartezeiten ergibt eine
überschneidungsfreie Gesamtzeit. Die Ansicht führt dafür keine neue Erfassung,
Berechnung auf dem Server oder zusätzliche Abfrage ein.

## Quellen und Verarbeitung

- Archivänderungen und Command-Änderungen werden transaktional in
  `statistics_work` vorgemerkt. Globale Sequenzwerte unterscheiden auch nach
  Löschen und erneutem Einfügen verschiedene Arbeitsgenerationen.
- Angenommene Nutzerprompts werden am Eingangsweg über Request-IDs einem Chat
  beziehungsweise Intent zugeordnet. Ihre Texte werden nicht dupliziert.
  Automatische Wiederverwendung des ursprünglichen Nutzertexts erzeugt keinen
  zusätzlichen Nutzerprompt.
- Native Nachrichten werden nach Session und Nachrichten-ID dedupliziert.
  Unteragenten besitzen eigene Session-Identitäten; Fortsetzungen zählen alte
  Nachrichten nicht erneut. Neuere Ausführungsarchive haben Vorrang vor
  älterem Backfill. Korrekturen ersetzen Beiträge statt sie nochmals zu addieren.
- Die Hintergrundverarbeitung bündelt Arbeit im Sekundentakt. Eine reservierte
  Datenbankverbindung und MVCC-Snapshots verhindern, dass die Auswertung den
  Writer für Agenten und Nachrichten belegt. Zähleränderungen werden als
  Differenz des bisherigen und neuen Beitrags angewandt.
- Projektion, Quellbestätigung und Ereignisversand sind getrennt:
  zunächst werden Messwerte und eine Benachrichtigungs-Outbox atomar gespeichert.
  Danach bestätigt eine kurze Transaktion nur unveränderte Quellgenerationen.
  Ein eigener kurzer Writer veröffentlicht die Benachrichtigungen. Ein Absturz
  zwischen diesen Schritten verliert keine Messwerte und zählt keine Beiträge
  doppelt. Neue Ereignisse machen den langen Quellsnapshot nicht ungültig.
- Historische Ereignisse werden über ihre typisierten Header verarbeitet,
  nicht durch Rekonstruktion alter Prompts und Anhänge. Laufende Commands
  verarbeiten ihre eigenen Ereignisse vorrangig vor globalem Backfill.
- Zeitintervalle werden mit einem inkrementellen Intervall-Multiset vereinigt.
  Parallelität zählt bei verstrichener Dauer einmal; beobachtete LLM- und
  Tool-Ausführungsdauern werden zusätzlich summiert. Modellrechenzeit wird nicht
  daraus abgeleitet.
- Historische Archive und Commands werden seitenweise über dauerhafte Cursor
  nachberechnet. Eine Erhöhung von `STATISTICS_VERSION` setzt ausschließlich
  abgeleitete Daten zurück und startet diesen Hintergrund-Rebuild erneut.
  Die relationalen Eingangs- und Ereignisdaten bleiben erhalten.

## Token-Semantik

Die eingebundene OpenCode-Version 2.4.1 normalisiert
`SessionUsage.tokens` bereits auf `nonCachedInputTokens`,
`visibleOutputTokens`, `reasoningTokens`, `cacheReadInputTokens` und
`cacheWriteInputTokens`. Deshalb sind die fünf Komponenten des vorhandenen
`factory_core::TokenUsage` disjunkt. Providerabhängiges Subtrahieren an dieser
Stelle würde die Normalisierung doppelt anwenden.

Gesamtsummen und Beiträge behalten auch Werte oberhalb von `u64::MAX`
ohne Fließkomma-Konvertierung. Gemeldete native Kosten sind keine Rechnung.

## Änderungserfassung während der Ausführung

Die vereinbarte Messgrenze ist **je Tool- beziehungsweise Revert-Vorgang**.
Ein einzelner Shell-Aufruf, der intern A→B→A schreibt, hat daher keine
Inhaltsdifferenz. Verschiedene Toolaufrufe und native Reverts werden dagegen
einzeln gezählt, auch wenn ihre Änderungen später vollständig verschwinden.

Der native Tool-Registry-Adapter liest Vorher-/Nachher-Inhalte im Arbeitsspeicher für potenziell
schreibende Tools, insbesondere Write/Edit/Patch, Shell und eigene Tools.
Bekannte reine Lese- und Steuerungswerkzeuge sind ausgenommen. Das gilt auch
für registrierte Tools, die Code Mode
direkt aufruft. Die zusätzliche Code-Mode-Grenze erfasst dessen direkte
Dateizugriffe. Vor einem verschachtelten Aufruf wird ein bereits entstandener
äußerer Zwischenstand abgeschlossen. Gemeinsame Grenzen verhindern doppeltes
Zählen derselben Änderung bei parallelen oder verschachtelten Aufrufen.
Fehler und Abbruch erhalten bereits erfolgte Änderungen.

Die Dateiliste kommt aus dem nativen **Live**-Ripgrep, nicht aus dem verzögert
aktualisierten Fuzzy-Suchindex. Es gelten dessen Projekt-/Ignore-Grenzen.
Symbolische Verknüpfungen werden nicht verfolgt. Native Revert- und Undo-
Ausführungen messen die tatsächlich an `Snapshot.restore` übergebenen Pfade;
die Erfassung löst selbst keinen Snapshot und keine Wiederherstellung aus.
Unveränderte Inhalte werden nicht dauerhaft kopiert und im Checkout werden
keine Statistikdateien oder Backups angelegt.

Der erste tatsächliche Vorher-Inhalt ist die Netto-Basis, nicht HEAD.
Vorhandene Nutzeränderungen werden dadurch nicht als Agentenarbeit gezählt.
Existenz wird getrennt von Inhaltsidentitäten gespeichert: Auch Anlegen/Löschen einer
leeren Datei ist eine Dateiänderung. Binärdaten erhalten eine Inhaltsidentität und
liefern keine Textzeilen. Unterbrochene Änderungsfolgen bleiben als fehlende
Messung sichtbar.

Die Messdaten stehen in eigenen typisierten, dauerhaften Bus-Ereignissen
`rpc.yoloforge.statistics`. Sie werden weder in Prompts noch Tool-Ergebnisse
oder Chatnachrichten geschrieben. Flüchtige Event-Metadaten und der volatile
SSE-Feed sind ausdrücklich keine Wiederanlaufquelle. Der native Bus behält
seinen dauerhaften Log; der authentifizierte Host-Endpunkt
`/factory-statistics` liefert daraus begrenzte Quellseiten.

Ein unabhängiger Runner-Hintergrundjob importiert diese Seiten mit einem
dauerhaften Cursor im Journal (Schema 37). Er bestätigt den Cursor erst nach
positivem Factory-Empfang aller Teilseiten. Die Factory erhält ausschließlich
Messwerte, Inhaltsidentitäten, Dateipfade und Zuordnungsdaten, **keine Inhalte,
Diffs, Hex-/Base64-Kopien oder lokalen Zeilenfingerprints**.
Sie prüft unveränderliche Ereignisidentitäten per Fingerprint.
Der empfangende Command bleibt als Herkunft am Ereignis gespeichert;
Fortsetzungen führen nicht zum erneuten Durchlaufen aller früheren Commands.
Wiederholungen zählen nicht erneut. Ein erfasster Toolbeitrag ersetzt seine
entsprechenden alten FileDiff-Zähler, statt zusätzlich zu ihnen zu zählen.
Dabei wird nur der neueste Archivbesitzer der konkreten Nachricht vorgemerkt,
niemals erneut die gesamte Unterhaltung.

Die dauerhafte lokale Erfassung enthält deduplizierte Zeilenfingerprints mit
einer Indexfolge statt Dateiinhalten. Der Runner berechnet Operationsvolumen
und Nettoänderungen daraus im Hintergrund. Sein Journal hält je logischer
Session beziehungsweise Intent nur Anfangs-/Endzustand; gleiche Zustände
werden über mehrere Pfade hinweg einmal gespeichert, ersetzte Zwischenstände
werden entfernt. Nutzerarbeit ist bereits Teil der ersten tatsächlichen Basis.
Hashing, Zeilenabgleich und Nettoauswertung halten dabei keinen Command-Journal-
Writer. Eine kurze revisionsgeprüfte Transaktion übernimmt vorbereitete Werte;
bei parallel geänderten Endpunkten wird die Seite erneut lokal ausgewertet.

Quellseiten sind auf 64 Ereignisse und insgesamt 256 Dateibeiträge begrenzt.
Ein begrenzter Stream-Leser misst auch lokale Seiten nach UTF-8-Bytegröße.
Eine Erfassungsgrenze liest höchstens 1 MiB geänderte Inhalte und 256 Beiträge;
Dateilesen ist zusätzlich auf 8 MiB je Datei und 64 MiB je Durchlauf begrenzt.
Unlesbare, zu große oder nicht eindeutig einem Chat zuzuordnende Änderungen
erhalten eine Messlücke, keine erfundenen Nullwerte oder Löschungen. Alte
Archive ohne diese Laufzeitquelle behalten ihre vorhandenen Meldungen; eine
historische vollständige Basis wird nicht erfunden.

Factory-Requests sind gemeinsam auf **1 MiB tatsächlich serialisiertes JSON**,
64 Ereignisteile und 64 Netto-Messwerte begrenzt. Ein Dateibeitrag besitzt einen
stabilen Teilindex innerhalb seines ursprünglichen Ereignisses; kleinere
Transportseiten ändern seine Identität nicht. Ein HTTP 413 teilt die Seite
weiter, statt denselben Request unverändert zu wiederholen. Lehnt ein Ingress
bereits einen einzelnen kompakten Messwert ab, bleiben Cursor und konkreter
Fehler dauerhaft erhalten. Andere Quellen laufen weiter; eine erneuerte
Factory-Registrierung löst automatisch eine neue Prüfung aus.

Beim Journal-Upgrade werden bekannte Quellen erneut lokal ausgewertet.
Ein eigener Hintergrundcursor entdeckt zusätzlich ältere Ausführungen in
Schritten von 16 Command-Headern. Die Factory ersetzt alte Empfangsformate an
derselben Quellidentität, prüft vorhandene Header und Messwerte und bewahrt
bereits projizierte Aktivintervalle. Alte mehrteilige Dateiquellen bleiben bis
zum atomaren Austausch ihrer Projektionsverweise lesbar. Wiederholungen und
ältere Netto-Revisionen addieren keine Beiträge.

## Abschließende Intent-Nettoauswertung

Der Schluss-Archivlauf merkt native Statistikquellen dauerhaft im Journal vor,
wartet aber nicht auf deren Auswertung oder Übertragung. Der dauerhafte Bus-Log
bleibt nach dem Löschen einer nativen Session-Projektion lesbar. Erst der
unabhängige Statistikjob bestätigt den letzten Quellcursor und beendet den
Import einer entfernten Session. Prompts, Antworten und Archivbereinigung
warten nicht auf Statistikrequests.

Nach dem bereits vorhandenen Review-/Veröffentlichungsschritt liest ein
Hintergrundjob dessen **unveränderlichen vorhandenen** Snapshot. Er erzeugt
weder einen neuen Snapshot noch Commit, Fetch, Branchwechsel oder Publish.
Der reine Zulässigkeitsentscheid sperrt Chats und Existing-Checkout-Sessions
vor diesem Git-Pfad.

Die betroffenen Pfade kommen seitenweise aus der vorbereiteten Intent-
Projektion, einschließlich früherer Runden und Unteragenten. Vorher wartet der
Job automatisch auf die Verarbeitung der angenommenen nativen Quellen.
Je Schluss-Seite werden höchstens 64 Pfade und 1 MiB Inhalte verarbeitet.
Auch diese Inhalte werden nur lokal ausgewertet und niemals als Statistik übertragen.
Gelöschte Dateien sind von leeren Dateien und nicht lesbaren Objektarten
unterscheidbar. Die abschließende Quelle korrigiert nur Nettoänderungen, nicht
das bereits gemessene Bearbeitungsvolumen. Sie kann keine fehlende erste Basis
ersetzen. Ein noch ausstehender Workflow-Snapshot wird nach dessen regulärer
Wiederherstellung automatisch erneut geprüft.

## Aktivintervalle der Unteragenten

Start, Erfolg, Fehler und Unterbrechung kommen aus den dauerhaften nativen
Ausführungsereignissen. Permission- und Formular-Wartegrenzen werden atomar
mit ihren nativen Ereignissen als Statistikfakten gespeichert. Mehrere
gleichzeitige Nutzeranfragen halten das Warteintervall offen, bis die letzte
beantwortet oder beendet wurde.

Der Projektionscursor, die Ausführungsphase und die offenen Anfrage-IDs werden
relational gespeichert und gemeinsam fortgeschrieben. Leerlauf zwischen zwei
Ausführungen zählt nicht als Aktivzeit. Parallele Unteragenten teilen die
vorhandene Intervallvereinigung, ihre verstrichene Zeit wird nicht addiert.
Offene Aktivintervalle reichen nur bis zur letzten bestätigten Prozess-
Ausführungsbeobachtung, nicht unbegrenzt über einen Verbindungsabbruch hinweg.
Das Lesen eines alten Logs nach einem Neustart bestätigt keine laufende
Ausführung. Ein neuer Start ohne vorheriges Abschlussereignis bewahrt den
gemessenen Teil; die Lücke bis zum neuen Start wird nicht als Aktivzeit ergänzt.
Die fehlende Abschlussmessung wird auf Desktop und Android ausgewiesen.
