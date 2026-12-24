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

## Prüfung und Betriebsgrenze

Datenbankfreie Regressionstests sichern die Trennung von Lese-/Schreibphase,
Cursor-/Quellenschutz, begrenzte Archivseiten und unabhängige Runner-Imports ab.
Es wurde keine Produktionsdatenbank verändert und kein Deployment ausgeführt.
Die Produktionslatenz muss nach regulärem Einspielen der Änderung anhand der
neuen getrennten Messpunkte `input_purge_plan` und `input_purge_apply` geprüft
werden; lokale Logiktests sind keine Messung des Produktionsservers.
