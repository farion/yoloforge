# Implementierungsabschluss und Wiederaufnahme (YOLO-606)

## Ursache

Der Runner behandelte einen ohne Abschlussantwort gestoppten Implementer als
`interrupted_review`: Er sicherte einen Review-Snapshot, setzte danach die
Agent-Phase von `Failed` auf `Succeeded` und lieferte diesen Zwischenstand als
erfolgreiches Ergebnis. Damit wurde die bestehende automatische Wiederaufnahme
umgangen. Der textbasierte Review konnte den Zwischenstand genehmigen.

Die Aktivitätsgruppen werteten dagegen nur native Abschlussnachrichten aus.
Fehlten diese, blieben gespeicherte Toolzustände `running` animiert, obwohl der
Factory-Auftrag bereits beendet war. Auch ausgeklappte Tools müssen dieselbe
Ausführungsprojektion verwenden; native Daten werden dafür nicht umgeschrieben.

Der Chat-Zähler hatte eine weitere Zustandslücke: `accepted` mit terminaler
Agent-Beobachtung wurde nicht als Abschlussarbeit gezählt. Zwischen nativer
Beendigung und Ergebniszustellung verschwand der Chat dadurch aus der Anzahl.

## Getrennte Entscheidungen

- **Ausführung:** `agent_execution_succeeded` und `implementation_complete` in
  `factory-core` entscheiden anhand des Ausführungsergebnisses. Ein Snapshot ist
  kein Abschluss. Alte Snapshot-Berichte mit Abbruchmarker zählen nicht als Erfolg.
- **Snapshot:** Der vorhandene Publication-Plan speichert die Verfügbarkeit des
  Git-Snapshots unabhängig vom Agent-Ergebnis. Ein erfolgreich abgeschlossener
  Implementer mit Snapshot-Fehler wiederholt nur die Sicherung, nicht die Umsetzung.
- **Wiederaufnahme:** Ein gestoppter Implementer bleibt `Failed`. Nach dem
  Archivabschluss setzt der Scheduler die bestehende Session mit
  `INTENT_RECOVERY_PROMPT` fort. Session, Workspace und Arbeitsdateien bleiben
  erhalten; das Journal schützt die Promptzustellung auch über Runner-Neustarts.
  Offene Eingaben, ausdrückliche Haltezustände und technische Fehler behalten ihre
  bestehenden Sperren.
- **Review und Integration:** Nur abgeschlossene Quellen dürfen Review,
  Integrationsaufträge und Abnahme erreichen. Der Scheduler korrigiert auch alte
  Zwischenstände, deren Snapshot als Erfolg gespeichert wurde. Die
  Integrationsprüfung schützt zusätzlich den gespeicherten Quellstand.
- **Darstellung:** Desktop und Android beenden die Toolanimation anhand des
  Ausführungsdatensatzes auch ohne native Endmarker. Eine neue Nutzernachricht
  begrenzt den vorherigen Turn. Native Inhalte und Toolstatus bleiben sichtbar.
  Der Chat-Zähler zählt Executor-Abschlussarbeit bis zum terminalen Command-Zustand,
  nicht nur bis zur letzten nativen Antwort.

## Regressionen ohne Factory-/PostgreSQL-Testdienst

- `factory-core`: Abbruch mit/ohne unverändertem Snapshot, alte Erfolgsberichte,
  idempotente Normalisierung, Wiederaufnahme nach Serialisierung, Trennung von
  Snapshot-Retry und Implementierung sowie Ausführungsabschluss.
- `factory-runner`: Erhalt von Session, Workspace und Teiländerungen sowie
  einmalige Wiederaufnahmezustellung über zwei Journal-Neustarts.
- `factoryd` (`stateless_`): Review-Vertrag, Abschlussprüfung und Chat-Zähler.
- Desktop: fehlende native Endmarker, ausgeklappte Toolanimation und neuer Turn.
- Android: dieselbe Zustandsmatrix und unveränderte native Tooldaten.

Die historische PostgreSQL-Fixture in `tests/tasks.rs` erwartet bei einem
abgebrochenen Snapshot nun Wiederaufnahme **vor** Review. Sie ist nicht Teil der
datenbankfreien lokalen Prüfungen.
