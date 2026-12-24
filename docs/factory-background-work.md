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

Die Übertragung kompakter Statistikmessungen ohne Dateiinhalte aus YOLO-735
ist inzwischen im Main-Arbeitsverzeichnis vorhanden. Diese Implementierung
bleibt erhalten; es wird kein zweites Statistikprotokoll eingeführt.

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
- Keine neuen persistierten Zähler, keine Live-Abfragen externer Systeme
  und keine verlängerten Timeouts.

## Weitere Umsetzung: Messung, Entscheidungen, Tokens und UI-Nachladen

1. Langsame Ansichtsrequests ab 250 ms protokollieren automatisch inhaltsfreie
   Detailzeiten: Gate, Pool, SQL, Prepare, gemeinsame Metadaten, Listenseite,
   Kontext, Navigation, Entscheidungscache, Tokens und Serialisierung.
   `FACTORY_READ_DIAGNOSTICS=1` protokolliert zusätzlich schnelle Requests.
   View-Namen sind fest vorgegeben; SQL, Argumente und Nutztexte werden nie
   protokolliert. Phasen sind teilweise verschachtelt, also nicht zu addieren.
2. `completed_decisions` liest ausschließlich die instanzlokale relationale
   Entscheidungscache-Tabelle. Historische Nachrichtenauswertung findet nur im
   Hintergrund statt. Schema 174 merkt Änderungen an Archiv, Command-Status,
   Fortschritt und aktuellem Direct-Turn in einer dauerhaften Queue vor.
   Ein Durchlauf plant höchstens 16 Commands auf reservierter Kapazität.
   Vor Cache-Schreiben und Event-Publizieren endet der Lesesnapshot;
   anschließend wird die Quellrevision atomar geprüft. Neue Änderungen bleiben
   eingereiht. Nur geänderte Ergebnisse erzeugen `direct.attention`.
   Nach Neustart werden nur aktuelle, nicht archivierte Chats vorgemerkt.
3. Die Tokenprojektion hält einen flüchtigen Abhängigkeitsindex nach Projekt,
   Root, nativer Session und Nachrichtenidentität. Korrekturen, Löschungen und
   Zuordnungsänderungen berechnen nur verbundene, betroffene Sessions neu.
   Beiträge werden pro Ausgabe-Bucket ersetzt; gesättigte Summen werden nicht
   rückwärts subtrahiert. Verarbeitung kopiert weder den kompletten Sample-Cache
   noch hält sie den von Frontends verwendeten Totals-Lock. Nur veränderte
   Intent-/Session-/Execution-Zähler werden veröffentlicht. Der erste Aufbau
   läuft ebenfalls im Hintergrund statt während des Serverstarts.
4. Desktop und Android nutzen nach Capability-Aushandlung `shared_since` und
   `shared_boot`. Der Server prüft in seinem Lesesnapshot höchstens 257 neue
   Event-Header. Bei Boot-Wechsel, unbekannten/verändernden Events oder mehr
   als 256 Events liefert er vollständige gemeinsame Metadaten.
   Ansonsten entfallen erneute Projektauswahl/Aggregation und Übertragung
   unveränderter Projekte, Picker-Fakten und Runner-Namen.
   Navigation, Inhalte, Fragen und Zähler bleiben frisch. Asynchron beobachtete
   Validierungsskripte bleiben als kleiner Picker-Patch frisch, auch ohne
   neues Event. Beide Clients restaurieren ausschließlich die freigegebenen
   gemeinsamen Felder; niemals vorherige Zeilen oder Statusinhalte.
   Alte Clients und Server behalten den vollständigen bisherigen Lesepfad.

## Prüfung und Betriebsgrenze

Datenbankfreie Regressionstests sichern die Trennung von Lese-/Schreibphase,
Cursor-/Quellenschutz, begrenzte Archivseiten und unabhängige Runner-Imports ab.
Die inkrementelle Tokenprojektion wird gegen die vollständige Referenzaggregation
geprüft, einschließlich Alias-Zusammenführung/-Trennung, Zuordnungsänderungen,
fehlender Messungen, Nullwerten, Korrekturen, Replay und Löschung gesättigter Summen.
Desktop- und Kotlin/JVM-Tests prüfen Boot-/Scope-Grenzen, unveränderte Live-Inhalte
und frische Skriptbeobachtungen bei wiederverwendeten gemeinsamen Metadaten.
Der vollständige Android-Gradle-Testlauf benötigt ein Android-SDK; auf diesem
Runner fehlt dessen Pfad. Die neue reine Kotlin-Cache-Logik wurde zusätzlich
isoliert mit dem vorhandenen Kotlin-Compiler und JUnit ausgeführt.
Es wurde keine Produktionsdatenbank verändert und kein Deployment ausgeführt.
Die Produktionslatenz muss nach regulärem Einspielen der Änderung anhand der
neuen getrennten Messpunkte `input_purge_plan` und `input_purge_apply` geprüft
werden; lokale Logiktests sind keine Messung des Produktionsservers.
