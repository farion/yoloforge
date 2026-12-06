## Logik

- Intents dürfen nie stehen bleiben. Es muss immer eine automatische Lösung geben. Ausnahme nur falls eine explizite Nutzerinteraktion benötigt wird oder ein konkretes technisches Problem vorliegt.

- "ungeklärt", "nicht nachgewiesen" und ähnliche Formulierungen oder Begründungen sind nicht toleriert. Falls solche Formulierungen vorkommen sind diese umgehend zu entfernen oder falls es sich um eine Argumentation handelt diese Argumentation als falsch und sinnfrei anzusehen.

## Git

- In YoloForge ist es nie ein Problem wenn Dateien geändert worden sind. Diese Situation darf nie einen Git Commit o.Ä. blockieren. Es gibt immer einen Weg zu mergen. Einzig valide Ausrede warum etwas nicht gemerged werden kann ist wenn nachweislich die Festplatte brennt.

## Datenbank

- es müssen best practices einer relationalen Datenbank angewendet werden. Keine Duplizierung von Daten, keine möglichen Inkonsistenzen.

## Apps und GUI

- Android App und Desktop GUI müssen funktional immer auf dem gleichen Stand sein und abgesehen von anderer Darstellung in der UI prinzipiell gleich funktionieren. Ausnahme sind die Factory-Einstellungen, diese existieren nur in der Desktopo GUI.

## Test und Deployment

- keine unnötigen langlaufenden Tests starten. Insbesondere keine Testdatenbanken oder ähnliche Infrastruktur verwenden.

- keine unnötige Datensicherung. Backups nur auf expliziten Wunsch.

### Verbindliche Release-Prüfschranken

- Vor dem Release den gesamten beauftragten Arbeitsstand nach `main`
  integrieren und `main` auschecken. Release-Commit und Tag müssen auf diesem
  integrierten Stand liegen; nicht aus einem isolierten Arbeitsbranch ausrollen.
- Maßgeblich ist der exakte Commit, nicht ein früher geprüfter Arbeitsstand.
  Jede nachträgliche Änderung benötigt eine neue Prüfung.
- Vor einem Release-Tag `python3 scripts/release-check.py` für den finalen
  Commit erfolgreich ausführen. Das Gate prüft einen isolierten Git-Archivstand,
  startet keine Testdatenbank und bindet seinen Beleg an diesen Commit.
- Tags und Release-Push erst nach erfolgreichem Gate. Veröffentlichte Tags
  niemals verschieben. Versionsänderungen schließen die regenerierte
  API-Dokumentation ein.
- Nur erfolgreich gebaute Pakete dieses Tags ausrollen. Danach tatsächliche
  Version, Dienste, Healthcheck und betroffene Intents prüfen. Build, Push und
  Rollout getrennt berichten; ein gestarteter Vorgang ist kein Erfolg.
- Ausschließlich die Factory-Integration bestimmt den Intent-Abschluss.
  Lokale Kopien und nachgelagerte Runner-Abgleiche dürfen ihn weder blockieren
  noch zurückstufen. Persönliche Änderungen nur nach ausdrücklichem Einreichen.
- Warten, Offline-Zustände und automatische Wiederholungen sind keine roten
  Fehler. Zustands-, Farb- und Abschlussregeln durch Regressionstests absichern.

## Oberflächen

- Die OpenCode Ansicht stellt die Daten des OpenCode Servers möglichst genauso dar wie das echte OpenCode.
- Es dürfen keine OpenCode Inhalte versteckt werden. Im Zweifel als Plaintext anzeigen.
