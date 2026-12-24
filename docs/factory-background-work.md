# Hintergrundverarbeitung: Zweck und Grenzen

## Befund am 24.12.2026

Die Produktionslogs zeigen Anhangbereinigung mit 32,5–35,5 Sekunden Laufzeit,
Desktop-Abfragen bis 13,3 Sekunden und zeitgleiche Runner-/Release-Timeouts.
Der Löschpfad hielt während historischer Suche und Datenumformung die globale
Workflow-Schreibsperre. Das frühere 50-ms-Budget wurde erst zwischen Datensätzen
geprüft und begrenzte weder Vorbereitung noch einzelne langsame Abfragen.

## Was tatsächlich benötigt wird

| Verarbeitung | Zweck | Entscheidung |
|---|---|---|
| Aktuelle Nachrichten und Toolausgaben übertragen | Desktop/Android zeigen die echte Unterhaltung | Beibehalten; nicht von vollständigem Historienexport abhängig |
| Gespeicherte Nachrichtenhistorie nachliefern | Verlauf bleibt nach Runner-Ausfall verfügbar | Beibehalten, aber getrennt von kritischer Runner-Wartung |
| Anhänge gelöschter Intents entfernen | Einen gespeicherten Löschauftrag auch für historische Kopien erfüllen | Nur für diesen Auftrag; Schutz fremder/gemeinsam genutzter Sessions bleibt erhalten |
| Alte historische Anhangfelder automatisch in Blob-Verweise umschreiben | Physisches Speicherformat ändern | Laufenden Umbau entfernt; Leser unterstützen beide Formen bereits |
| Statistik-/Tokenprojektionen | Vorhandene Zähler für schnelle Ansichten bereitstellen | Hintergrundkapazität begrenzen, nicht in Ansichtsrequests berechnen |
| Statistikquellen vom Runner importieren | Statistikdaten nachliefern | Getrennt von Presence, Antworten und Recovery; Fehler verursachen keinen engen Retry-Takt |
| Git-/Projekt-Sync | Explizit gewünschter eigenständiger Sync | Nicht Teil von Chatstart/-abschluss oder dieser Bereinigung |

Es gibt keinen Grund, normale Chats, Intents oder Releases auf Anhangbereinigung,
historische Speicherformatkonvertierung oder optionale Statistikimporte warten
zu lassen. Fehlgeschlagene Löschaufträge werden nicht als erledigt markiert und
Warnungen werden nicht nur ausgeblendet.

## Änderung am Löschpfad

1. Suche, Besitzprüfung, Lesen alter Nutzdaten, Redigieren, Serialisierung und
   Hash-Berechnung erfolgen in einem MVCC-Lesesnapshot auf der reservierten
   Hintergrundverbindung – ohne Workflow-Schreibsperre und ohne Vordergrundpool.
2. Der Schreibteil prüft Quellen-Grenzen, aktuellen Löschzustand und Cursor.
   Ein inzwischen geänderter Stand verwirft den Plan statt neue Daten zu
   überschreiben. Ein belegter Writer lässt die Wartung zurückstehen.
3. Ein Durchlauf schreibt höchstens einen vorbereiteten Bereinigungsdatensatz.
   SQL- und Lock-Deadlines schützen diesen kurzen Schreibteil zusätzlich.
4. Archivkandidaten werden über Command/Sequence auf eine materialisierte Seite
   begrenzt, bevor native Dateifelder untersucht werden. Leere Bereiche werden
   über den dauerhaften Cursor fortgesetzt, nicht erneut vollständig durchsucht.
5. Historische Kopien erzeugen bei Bedarf einen exakt zugeordneten Runner-Auftrag.
   Vor dessen Bestätigung werden die zugehörigen Archivbytes nicht redigiert.
6. Runner-Löschbestätigungen speichern nur ihre Bestätigung. Sie führen keine
   historische Suche oder anschließende Bereinigung im HTTP-Request aus.

## Weitere entfernte Arbeit

- Token-Zähler rekonstruieren nicht mehr bei reinen Command-/Frage-Statusmeldungen
  oder Statistik-Veröffentlichungen sämtliche historischen Zuordnungen.
  Eigentümer, Prompt-Identitäten und Command-Zuordnungen werden im vorhandenen
  flüchtigen Cache wiederverwendet; unbekannte Ereignisarten bleiben vorsichtshalber
  invalidierend. Archivkorrekturen behalten ihre dauerhafte Dirty-Queue.
- Eine leere Statistik-Outbox fordert nicht mehr jede Sekunde die globale
  Workflow-Schreibsperre an. Nur vorhandene Benachrichtigungen gehen in den
  unveränderten transaktionalen Zustellpfad.
- Ein Runner-Löschauftrag führt keinen vollständigen `VACUUM` mehr aus.
  Alle Journal-Verbindungen löschen freigegebene Zellen mit `secure_delete=ON`.
  Danach wird das WAL ohne Wartezeit zurückgesetzt. Solange ein aktiver Leser
  alte WAL-Seiten festhält, bleibt die Löschbestätigung ausstehend; der Runner
  wartet dafür weder auf seine gemeinsame Schreibsperre noch auf den Leser.
- Runner-Löschung läuft auf der bereits getrennten historischen Wartungsspur,
  nicht vor Antwortzustellung, Presence und Befehls-Recovery.
- Meldet ein Runner für einen Löschauftrag ein konkretes Speicher-/Zuordnungsproblem,
  bleibt der Auftrag sichtbar und wird automatisch alle fünf Minuten erneut
  geprüft statt unverändert alle fünfzehn Sekunden. Neue und noch nicht
  fehlgeschlagene Aufträge behalten den bisherigen kurzen Zustellabstand.

Die Übertragung kompakter Statistikmessungen ohne Dateiinhalte wurde in
YOLO-735 geprüft. Beim letzten gelesenen Factory-Stand war dessen Übernahme
wegen eines Merge-Konflikts noch eingereiht. Die neue Übertragung ist im hier
bearbeiteten Main-Arbeitsverzeichnis noch nicht vorhanden und wird nicht
parallel neu erfunden.

## Desktop-Abfragen

Nach dem Start von Factory 0.2.157 zeigen die aktuellen Prozesslogs weiterhin
`desktop_view` mit bis zu 5103 ms Verarbeitung und 2510 ms Pool-Wartezeit.
Das sind Gesamtzeiten, keine Zuordnung dieser Laufzeit zu einer einzelnen SQL-Abfrage.
Die weitere Codeprüfung hat unabhängig davon doppelte Verarbeitung im Lesepfad
gefunden und entfernt:

- Die Projektauswahl begrenzt zuerst die ausgewählten Projekte und berechnet
  Aufmerksamkeitsrang sowie Wartefrist in einem gemeinsamen Gruppierungsschritt.
  Sie liest dafür ausschließlich Ticketzustände, die nach dem gemeinsamen
  Statusvertrag in der Übersicht sichtbar sind. Ausgeblendete historische
  Zustände haben schon vorher zu beiden Werten nur `NULL` beigetragen.
- Navigation und Listen-Zähler verwenden innerhalb derselben Antwort dasselbe
  `IntentCounts`-Ergebnis. Eine zusätzliche Auswertung der Bucket-Mitgliedschaft
  und ein erneuter Pool-Zugriff für dieselbe Projekt-ID entfallen.
  Abweichende Navigations-/Listenprojekte behalten getrennte Zähler.
- Die Zählabfrage verknüpft die bestehende Archiv-Mitgliedschaft einmal, statt
  denselben korrelierten Archivtest in drei Aggregate-Filtern auszuwerten.
  Versionsfingerabdruck, Löschfilter und Archiv-vor-Entwurf-Priorität bleiben erhalten.
- Keine neuen persistierten Zähler, keine Live-Abfragen externer Systeme,
  keine verlängerten Timeouts und keine Änderung des Desktop-/Android-Protokolls.

## Prüfung und Betriebsgrenze

Datenbankfreie Regressionstests sichern die Trennung von Lese-/Schreibphase,
Cursor-/Quellenschutz, begrenzte Archivseiten und unabhängige Runner-Imports ab.
Es wurde keine Produktionsdatenbank verändert und kein Deployment ausgeführt.
Die Produktionslatenz muss nach regulärem Einspielen der Änderung anhand der
neuen getrennten Messpunkte `input_purge_plan` und `input_purge_apply` geprüft
werden; lokale Logiktests sind keine Messung des Produktionsservers.
