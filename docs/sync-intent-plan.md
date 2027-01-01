# Umsetzungsplan: Git-Sync und Intent-Abschluss

Umsetzungsentscheidungen und Abnahmekriterien.

## Fachliche Ziele

- Sync verteilt Änderungen auch bei fehlerhaftem Projektcode. Lokale Kopien,
  Chat-Checkouts, Runner und externe Quellen verwenden dieselbe Regel. Weder
  der Auslöser noch eine automatische Git-Konfliktlösung starten die
  Projektvalidierung. Git muss lokale Arbeit erhalten. Verbindungsfehler,
  belegte Checkouts und unterbrochene Transfers werden automatisch weiterbearbeitet.
- Pro Intent startet höchstens ein Validierungslauf. Er prüft das erste fertige
  Merge-Ergebnis. Läuft `main` weiter, darf das zuletzt zusammengeführte
  Ergebnis ohne erneute Validierung in `main` gelangen. Das Verteilen auf
  einzelne Geräte erfolgt unabhängig.
  Keine zusätzliche Projektqualitätsanzeige.
- Die Sync-Ansicht erklärt pro Ziel die tatsächliche Aktion oder den konkreten
  Grund für die Verzögerung bis zur verursachenden Instanz. Das optionale
  Live-Protokoll ergänzt diese Erklärung.

## Entscheidung: höchstens ein Prüflauf pro Intent

Beispiel: Der Intent wird auf `main` A als Kandidat K zusammengeführt. Während
K geprüft wird, bringt ein Desktop-Sync `main` auf B. Ein neues Merge-Ergebnis
K2 enthält möglicherweise anderen Code. Die Factory übernimmt K2 ohne zweite
Prüfung. Das Prüfprotokoll nennt weiterhin K, die Main-Übernahme K2.

- Während der Prüfung bleibt `main` für Sync frei. Bei erfolgreicher Prüfung
  und Aufnahme der Änderung in `main` ist der Intent fertig, auch wenn K2
  vom geprüften K abweicht.
- Bei einem gemeldeten Prüfungsfehler: Im selben Intent automatisch
  korrigieren, die Korrektur ohne zweiten Prüflauf integrieren und das
  ursprüngliche Fehlerergebnis im Verlauf erhalten.
- Nach einem tatsächlichen Start verbrauchen auch Abbruch oder Runner-Ausfall
  den einzigen Versuch. Zustellfehler vor dem Start automatisch beheben.
  Einen fehlenden oder abgebrochenen Lauf nie als Erfolg ausgeben.

## Abnahmebeispiele für die Anzeige

Beispieldaten, keine fest vorgegebenen Statusmeldungen:

| Situation | Sichtbarer Text |
|---|---|
| Ruhefrist | Desktop · 7 Dateien geändert. Automatischer Commit in 2:14 min. |
| Abhängigkeit | Desktop · Commit `b92e341` liegt bei der Factory. Sie löst zuerst den Konflikt in `src/app.rs` aus Einreichung 41 auf Runner Linux. |
| Lokale Sperre | Runner Linux · Checkout belegt: Desktop-Einreichung 42 schreibt den Index seit 8 s. Danach wird `main` aktualisiert. |
| Transportfehler | Runner Windows · `git fetch` abgebrochen: Verbindung zurückgesetzt. Neuer Versuch in 12 s. |
| Erfolg | Desktop · `main` auf `b92e341` aktualisiert, keine lokalen Änderungen. |

Nur belegte Details anzeigen. Bei Verbindungsabbruch Zeitpunkt der letzten
Meldung, konkreten Übertragungsfehler und nächste Aktion nennen. Keine
vermutete Ursache auf einem unerreichbaren Gerät ausgeben.

## Arbeitspakete für GPT‑6.1 Sol

1. **Gemeinsame Regeln und Schnittstellen.** Auslöser, Integrationsquelle,
   Merge-Kandidat und Abschlussbedingung festlegen. Die Obergrenze pro
   Intent durch Abnahmetests absichern. Statusmodell in
   `factory-protocol/src/project_sync.rs` abwärtskompatibel erweitern.
2. **Factory und Intent-Abschluss.** Siehe technische Schritte unten.
3. **Ursachen für Verzögerungen.** In `project_sync_storage.rs` die Informationen
   hinter `requires_input` erhalten. Über `sync_targets.rs` und `project.sync`
   die betroffene Kopie mit Einreichung, aktiver Operation, blockierendem
   Auftrag und dessen Ursache verbinden. Beginn, letzte Änderung und geplanten
   Wiederholungszeitpunkt aus der Verarbeitung liefern. Nur echte Abhängigkeiten
   anzeigen, keine beliebige gleichzeitig laufende Factory-Arbeit.
4. **Live-Ausgabe an der Quelle.** Das vorhandene Factory-Git-Journal und die
   Git-Prozessaufrufe von Runner und Desktop erweitern. Befehlsstart,
   Ausgabestücke und Ende mit Gerät, Arbeitsverzeichnis, Vorgangs-ID, Reihenfolge,
   Zeit, Exit-Code und Dauer zuordnen. Textausgaben von stdout/stderr während
   der Ausführung liefern. Binäre Git-Transfers als Transfer anzeigen.
   Zugangsdaten vor Übertragung und Speicherung entfernen. Bestehende
   Protokollgrenzen sichtbar machen und nach Wiederverbindung ab der letzten
   Position fortsetzen. Keine zusätzlichen Git-Aufrufe aus der Ansicht.
5. **Desktop und Android.** Pro Ziel immer die konkrete Ursache anzeigen.
   Ein lokal gespeicherter Schalter „Live-CLI“ blendet wie in der OpenCode-
   Overview die letzten drei nicht leeren Zeilen ein. Aufklappen öffnet die
   fortlaufende, kopierbare Ausgabe mit Gerätefilter. Beim Hochscrollen pausiert
   das automatische Mitlaufen. Der Schalter steuert allein die Darstellung.
   Die Anzeige liest echte Sync-Prozesse; sie öffnet keine interaktive Shell.
6. **Zusammenführung und Auslieferung.** Zuerst kompatible Statusdaten bereitstellen,
   dann beide Clients anschließen. Offene Altaufträge nach Herkunft behandeln,
   laufende Integrationen und lokale Änderungen erhalten. Nach den Abnahmetests
   die bestehende Sync-Dokumentation aktualisieren.

Nach Paket 1 können die Pakete 2–4 parallel bearbeitet werden. Paket 5 kann
mit gemeinsamen Beispieldaten starten. Paket 6 prüft den vollständigen Ablauf.

### Paket 2: Verarbeitung in `crates/factoryd/src/store/`

- In `project_integrations/processing.rs` Sync und Intent getrennt verarbeiten.
  Keine gemischten Sammelkandidaten. Für Sync sowohl die Einreihung zur Prüfung
  als auch die Abhängigkeit der Übernahme vom Prüferfolg entfernen. Bei
  Konfliktlösung und Wiederaufnahme in `project_integrations.rs` die ursprüngliche
  Herkunft beibehalten.
- In `project_integrations/reviewed.rs` den direkten Abschluss nach sauberem
  Merge durch die Übergabe des finalen Intent-Kandidaten zur Prüfung ersetzen.
  Erst nach der letzten Konfliktlösung prüfen.
- In `project_checks.rs` den Prüflauf über die dauerhafte Intent-Identität
  zuordnen. Eine neue Commit-ID, Integration, Reparatur oder Runner-Zuteilung
  erneuert das Kontingent nicht. Parallele Starts atomar verhindern. Abbruch vor Skriptstart,
  Verbindungsverlust während der Ausführung und fachlichen Fehler unterscheiden.
  Vor einer erneuten Zuteilung den vorhandenen Lauf abgleichen.
- Bei der Übernahme die erwartete Basis atomar mit `main` vergleichen.
  Einen inzwischen veränderten Stand neu zusammenführen, ohne erneut zu prüfen.
  In `intent_state.rs` Prüfergebnis des Intents und tatsächliche Main-Übernahme
  getrennt auswerten. Keine Gleichheit der beiden Commit-IDs voraussetzen.

## Abnahmetests

1. Fehlerhaftes Projekt mit absichtlich fehlschlagendem Validierungsskript:
   manuell, nach Ruhefrist und nach Chatabschluss einreichen. Alle erreichbaren
   Kopien erhalten den gemeinsamen Stand, das Skript startet nullmal. Denselben
   Fall mit automatisch gelöstem Konflikt prüfen.
2. Intent mit sauberem Merge und Intent mit Konfliktlösung: jeweils das erste
   fertige Merge-Ergebnis einmal prüfen. Weder Review, erfolgreiche Prüfung allein noch eine
   Gerätequittung dürfen den Intent abschließen. Nach Aufnahme in `main` darf
   ein Offline-Gerät den Abschluss nicht verzögern.
3. Doppelzustellung, Neustart, abgebrochene Verbindung, fehlendes Skript,
   Prüfungsfehler und Änderung von `main` während der Prüfung simulieren.
   Aufrufzahl und tatsächlich übernommenen Commit unabhängig prüfen. Im Fall
   A → B muss der Sync vor Prüfende ankommen, K der einzige geprüfte Commit
   bleiben und K2 beide Änderungen enthalten. Auch nach Reparatur kein zweiter Start.
4. Zwei Geräte und eine blockierte Factory simulieren. Beide Clients zeigen
   denselben Verursacher. Nach Auflösung der Sperre verschwindet die alte
   Begründung. Ein Offline-Ziel zeigt keine laufende Verarbeitung.
5. Lang laufender Git-Prozess: Ausgabe vor Prozessende sichtbar, Umschalten
   startet keinen Befehl neu. Verbindungswechsel, große Ausgaben, sensible
   Argumente und langsame Leser prüfen. Die Anzeige darf den Sync nicht bremsen.

Die Tests verwenden zustandslose Entscheidungslogik, bestehende Client-Fixtures
und temporäre lokale Git-Repositories ohne Testdatenbank oder Factory-Dienst.
