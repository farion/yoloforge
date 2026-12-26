# Intent-Ladezeiten: Implementierungsstand und Messungen

## Änderungen

- Desktop öffnet bzw. aktiviert den Intent-Tab im Klick-Frame, ohne auf
  `intent_context` zu warten. Fehlende Ausführungen erhalten einen
  Intent-bezogenen Platzhalter. Späte Antworten lösen diesen auf, ohne einen
  anderen Tab oder die Overview zu verlassen. Routing-Warten und fehlende
  Ausführung sind getrennte Zustände.
- Erstladung, ältere Kontextseiten und Phasenaktualisierung verwenden dieselbe
  In-flight-Sperre. Der erste Kontext zählt als Phasenaktualisierung; die
  Aktualisierungszeit wird je Intent geführt und nach Empfang gesetzt.
- Ein Intent-Kontext gilt nicht mehr automatisch als vollständig geladener
  Session-Kontext. Vorschauzeilen, Cursor und Promptdaten ersetzen keine
  abgeschlossene Archiv-Erstladung. Fehlende Bereiche verwenden bestehende
  History-Skeletons; Hintergrundrequests verdecken geladene Bereiche nicht.
- Android öffnet auch reine Archivkacheln direkt in der Conversation. Bekannte
  native Ausführungen werden vor Kontext, Settings und Zusatzdaten gelesen und
  angezeigt. Derselbe Reader und seine bestehenden Cursor bleiben erhalten.
  Eine identische erste Quellenauswahl wird nicht unmittelbar erneut gelesen.
  Kontext-, Zusatzdaten-, Eingangs- und Ereignisbereitschaft bleiben getrennt
  von der nativen Archivbereitschaft.
- Server bestimmt die aktuelle Nachrichtenversion nur aus den schmalen
  `archive_conversation_messages`-Zuordnungen. Archivmetadaten werden erst
  hinter der 33-Kandidaten-Grenze über den bestehenden Primärschlüssel geladen.
  Native Position, Identität, Versionswahl und beide Cursorarten bleiben erhalten.
- Die bestehende SQL-Diagnostik zählt jetzt auch gestreamte Abfragen und deren
  Wartezeit beim Abruf der Zeilen. Mappingzeit wird nicht als SQL-Zeit gerechnet;
  die Zeilen eines Streams erhöhen nicht künstlich die SQL-Aufrufzahl.
- Nach ausdrücklicher Zustimmung zur Erweiterung des bestehenden Mechanismus:
  Schema 190 ergänzt ausschließlich relationale Änderungsmarker je Integration.
  Der vorhandene Desktop-Hintergrundworker rekonstruiert nur fehlende/geänderte
  Timeline-Projektionen, höchstens acht je Batch. Weitere Batches laufen über
  denselben revisionsgesicherten PostgreSQL-Outbox-Mechanismus.
  Kontextrequests rekonstruieren keine Timeline und reihen keine Arbeit ein.
  Zeitabhängiger Integrationsfortschritt bleibt ein kleiner indizierter
  Direktlookup. `integration_pending` kennzeichnet die fehlende Erstprojektion
  auf Desktop und Android; geladene Timeline-Inhalte bleiben bei Aktualisierungen
  sichtbar. Es gibt keine persistente Timeline-Kopie und keine zweite
  Synchronisierung.

## Ausgeführte Prüfungen

Keine Datenbank, Factory-Dienste, Benutzer-GUIs oder Emulatoren gestartet.
Android-Viewporttests laufen lokal unter Robolectric. Nach ausdrücklicher
Freigabe des bestehenden SSH-Zugangs wurden Diagnose-Logs und SELECT-Pläne
auf der bereits laufenden Factory/PostgreSQL-Instanz gelesen; alle
Plan-/Vergleichsabfragen liefen in `BEGIN READ ONLY` mit Statement-Timeout.

- Neuer Desktoptest hält die Kontextantwort während 20 **simulierter**
  UI-Sekunden zurück. Der richtige Tab ist bereits im Klick-Frame aktiv.
  Gemessene lokale Debug-Testdauer für Klick-Frame und einen weiteren Frame:
  **6.757 ms** (`intent_click_two_frames_us=6757`, einzelner Lauf).
  Das ist keine Messung der Produktions-Ladezeit und kein Vorher/Nachher-SQL-Vergleich.
- Abschließender fokussierter Desktoplauf `intent`: **150 erfolgreiche Tests**;
  zusätzlicher Overview-Kachellauf: **2 erfolgreiche Tests**.
  Neue Tests sichern parallele Taböffnungen, Fokus, Request-Deduplizierung,
  Routing-Warten, Erstladung trotz Prompt/Vorschau sowie fehlende/geladene
  Integrationsprojektionen. Außerdem zuvor `opencode_`: **44 erfolgreiche Tests**
  für Verlaufsladen und Seitennavigation.
- Android: **24 erfolgreiche Tests** aus `IntentLoadingViewportTest`,
  `ConversationArchiveReaderTest`, `ConversationNativeOrderTest` und
  `IntentHistoryProjectionTest`; darunter ältere Seiten, Versionswahl und
  native Reihenfolge.
- Server: **513 erfolgreiche datenbankfreie `stateless_`-Tests**, einschließlich
  Begrenzung vor Metadatenabruf, Streaming-Diagnostik, Projektauswahl nach
  Integrationsrevision sowie Schema-/Invalidierungsverträge.
- Protokoll: **8 erfolgreiche `desktop_reads`-Tests**, einschließlich des
  abwärtskompatiblen Standardwerts für `integration_pending`.
- `python3 scripts/preflight.py`: erfolgreich (Syntax-/Vertragsprüfungen).

## Produktionsdiagnose und vergleichbare SQL-Messungen

Die Runner-Prozesslogs und lokalen Journale enthielten keine passenden
Lesemessungen. Nach dem Hinweis des Nutzers wurde der konfigurierte SSH-Alias
`rs9tm` verwendet. Die Factory läuft dort in `yoloforge-factory-1`, PostgreSQL
in `yoloforge-postgres-1`. Es wurden weder Konfigurationen geändert noch
Prozesse gestartet, neu gestartet oder deployt.

Vorhandene `factory_read_timing`-Zeilen zeigten:

| Request | Gesamt | Poolwarten | Serialisierung |
|---|---:|---:|---:|
| Archivfenster | 21.389 s | 21.239 s | 0.004 ms |
| Intent-Kontext | 13.036 s | 9.038 s | 0.203 ms |

Die damals protokollierten SQL-Werte unterschätzen gestreamte Abfragen; dieser
Messfehler wurde im Code korrigiert. Poolwarten dominiert den belegten
21-Sekunden-Archivrequest. Eine langsame Abfrage hält dabei Reader-Kapazität
unnötig lange belegt: Der alte Plan des großen Verlaufs las die gesamte
`archive_messages`-Relation (rund 217700 Zeilen) vor der Seitengrenze.
Der neue Plan verwendet für diese Relation 33 Primärschlüssel-Lookups.
Kein zusätzlicher Index und keine persistente Datenkopie wurden eingeführt.

Vergleich auf denselben 34190 Zuordnungen aus 30 Ausführungen, davon 2042
aktuelle Nachrichten. Die Abfragen liefen abwechselnd in derselben
schreibgeschützten Transaktion, `EXPLAIN (ANALYZE, BUFFERS)`:

| Paar | Alter Plan | Neuer Plan |
|---|---:|---:|
| 1, erster Zugriff / Cacheaufwärmung | 3341.446 ms | 75.089 ms |
| 2, warm | 77.898 ms | 67.972 ms |
| 3, warm | 111.236 ms | 73.528 ms |

Nur die warmen Paare sind als Laufzeitvergleich heranzuziehen: Mittelwerte
94.567 → 70.750 ms, rund **25.2 % weniger Abfragezeit** in diesen zwei Paaren.
Das erste Paar ist wegen unterschiedlicher Cachewärme kein
Vorher/Nachher-Faktor. Ein separater erster Planaufruf des alten SQL benötigte
4248.152 ms. Es wurde kein Cache geleert.

Zusätzliche SQL-Ergebnisvergleiche auf zwei realen Verläufen mit 30 bzw.
140 Ausführungen ergaben jeweils **0 Abweichungen** für Erstseite, ältere
Seite und Deltafenster. Verglichen wurden nur Header, Position und Cursor,
keine Nachrichteninhalte exportiert.

Ein vorhandener lokaler Render-Profiler-Capture (nicht derselbe langsame
Request) enthielt 138 Frames für Sessions/Session: durchschnittlich 5.115 ms
`egui.total`, 4.452 ms `app.shell`, 0.023 ms `app.receive`. Dies ordnet den
vorhandenen Render-Capture ein, ersetzt aber keine korrelierte Messung des
betroffenen Klicks.

## Grenzen der ausgeführten Messung

Die Auswirkungen auf die Poolwartezeit nach Installation der Änderungen wurden
nicht gemessen: Ein Deployment war ausdrücklich ausgeschlossen. Auch die neue
Schema-190-Migration wurde nicht gegen die laufende Produktionsdatenbank
ausgeführt. Migration und Invalidierungsabdeckung werden datenbankfrei geprüft;
eine spätere Installation gehört nicht zu diesem Lauf. Review und eine
gegebenenfalls anschließend freigegebene Integration übernimmt die Factory;
dieser Arbeitsstand wurde nicht deployt.
