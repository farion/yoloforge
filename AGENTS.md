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

## Oberflächen

- Die OpenCode Ansicht stellt die Daten des OpenCode Servers möglichst genauso dar wie das echte OpenCode.
- Es dürfen keine OpenCode Inhalte versteckt werden. Im Zweifel als Plaintext anzeigen.
