# Funktionserhalt der gemeinsamen Intent-Ansicht

Der Wechsel von Phasen-Tabs zum chronologischen Dokument darf vorhandene
Komponenten nicht durch reduzierte Nachbauten ersetzen. Desktop und Android
verwenden deshalb wieder gemeinsame Komponenten für Settings und
Wiederherstellungsaktionen.

## Reparierte Ursachen

| Bereich | Ursache und Korrektur | Automatische Absicherung |
| --- | --- | --- |
| Originalauftrag | Die Anzeige hing vom vollständigen Nachladen aller älteren Sessions ab. Auftrag und Anhänge sind davon unabhängig erreichbar; geänderte Intent-Revisionen aktualisieren den Auftrag. | Desktop-Render-Test mit offenen Archiv- und Abschnittscursorn; Android-Detail-Tests |
| Settings | Der neue Ansichtspfad übersprang die bisherigen Settings. Beide Ansichten nutzen wieder dieselbe Darstellung für Runner, Modell, Grill me, Projektwissen und MCPs. | Desktop-Render-Test; Android-Detail-Tests und Kompilierung |
| Fehler und Wiederherstellung | Der frühe Wechsel in die neue Ansicht umging die vorhandenen Problem-Komponenten. Diese stehen wieder im scrollbaren Dokument einschließlich ihrer bestehenden Aktionen. | Desktop-Render-Test einschließlich Aktionsgeometrie; bestehende Intent-/Recovery-Logiktests |
| Native Archivfehler | Der neue Pfad zeigte gespeicherte Lesefehler nicht an. Anzeige und Wiederholung verwenden den vorhandenen Archivcursor; geladene Nachrichten bleiben erhalten. | Desktop-Render-/Klicktest |
| Fragen | Eine bereits eingereihte Antwort konnte vor einer noch offenen Frage ausgewählt werden. Veraltete Detaildaten durften außerdem aktuelle Frageidentitäten überdecken. Offene Fragen haben Vorrang; Detaildaten müssen Zustand und Update-Sequenz entsprechen. Fehler sind gezielt wiederholbar, ohne Anfrage pro Frame. | Desktop-Auswahl- und Klicktests |
| Prompt-Tastatur | Die Prompt-Historie fing Strg+A ab und verschob den Cursor zum Zeilenanfang. Die Standardaktion bleibt nun beim Texteditor. | Desktop-Interaktionstest für vollständige Unicode-Auswahl, Kopieren und Ersetzen, jeweils mit und ohne Historie |
| Historische Ausgaben | Die Detailantwort wurde nur für die aktuelle native Session akzeptiert, nicht für andere Ausführungen desselben Intents. Die Zuordnung prüft jetzt die Intent-Mitgliedschaft; kompakte Metadaten löschen keine bereits geladenen vollständigen Ergebnisse. | Desktop-Ereignistest und Android-Projektionstest, einschließlich fremder Ausführungen und verzögerter Metadaten |
| Android-Kontext | Der geladene Intent-Kontext aktualisierte den für Problem-Aktionen verwendeten Snapshot nicht. Kontext und aktuelle Probleme werden revisionssicher übernommen; behobene Probleme werden entfernt. | Android-Projektionstests |
| Android-Teilfehler | Fehler beim Laden von Auftrag, Settings oder MCP-Namen brachen die gesamte Verlaufsaktualisierung ab. Diese Details haben getrennte Fehler und einen expliziten Wiederholungsweg; nicht verfügbare Settings erzeugen keine Pollingschleife. | Android-Detail-Tests, einschließlich Abbruch und Wiederholung |

## Weiterhin verwendete Regressionstests

- Phasenwechsel erhalten einen einzigen editierbaren Entwurf; gesperrt wird
  ausschließlich das Senden.
- Ergänzungen vor der ersten nativen Session behalten den Intent als Ziel.
- Nachgeladene und wiederholte Archive erhalten native Reihenfolge,
  Originaltexte, Besitzer und Scrollanker.
- Abschnittssprünge laden nicht sämtliche dazwischenliegenden Sessions.
- Bestehende Intent-Tests prüfen Abnahme, Wiederherstellung, Navigation,
  Statusdarstellung und Verwaltung.

Die gesonderten Darstellungsänderungen aus **YOLO-720** (unter anderem
Reihenfolge, Toolgruppen und Promptfußzeile) werden nicht durch einen zweiten
Renderer in dieser Reparatur ersetzt. Ihre Integration muss diese gemeinsamen
Komponenten und Tests erhalten.

Prüfungen laufen ohne Testdatenbank, Factory-Dienste oder Benutzer-GUI.
Diese Tests ersetzen keine Behauptung über einen bereits veröffentlichten
Desktop- oder Android-Build.

## Prüfergebnis dieser Reparatur

- 157 unterschiedliche Desktop-Tests erfolgreich (`intent_` und `prompt_`).
- 94 unterschiedliche Android-Unit-Tests erfolgreich; Haupt- und Testquellen
  kompiliert. Abgedeckt sind Intent-Verlauf, Eingabepolitik, Detail-Teilfehler,
  Kontextprojektion, IntentFlow, Zustandsvertrag und Detail-ViewModel.
- `python3 scripts/preflight.py --scope source` erfolgreich.
- Strg+A vor der Korrektur im Interaktionstest reproduziert: Cursorbereich
  `11..11` statt vollständiger Unicode-Auswahl `0..18`.
- Kein Release oder Deployment ausgeführt.
