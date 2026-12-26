# Native Shell-Auswahl

Recherchierter OpenCode-Stand: `749499592f03a9d566f94e3a5feadb7f13cef7a8`.

- `packages/tui/src/routes/session/composer/shell-tab.tsx`: Auswahl über
  `data.shell.listBySession(sessionID).filter(shell => shell.status === "running")`.
  Abgeschlossene Shells bleiben nicht im Menü.
- `packages/core/src/shell.ts`: `Shell.list` liefert laufende Prozesse.
- `packages/core/src/tool/plugin/shell.ts`: Vordergrund- und Hintergrundaufrufe
  verwenden denselben Shell-Dienst. Die Metadaten enthalten Session und Toolcall.
  Ein abgeschlossener Toolcall kann einen weiterhin laufenden Hintergrundprozess
  repräsentieren. Der Prozess überlebt den Turn, nicht nur seine Ausgabebox.
- `packages/tui/src/component/dialog-shell-output.tsx`: Ausgabe hat einen
  eigenständigen Dialog. Das Schließen ist keine Prozessbeendigung.

Für die Factory-Navigation reicht daher weder die Anzahl von Shell-Toolcalls
noch der Factory-Agentenstatus. Die native Shell-Liste muss unabhängig vom
ausgewählten Verlauf und auch nach Turn-Abschluss weitergeführt werden.
`Subagent.complete` im Factory-Archiv bedeutet vollständige Archivierung,
nicht native Session-Aktivität.

## Umsetzung in YoloForge

- Der vorhandene unabhängige Runner-Import liest den nativen Session-Baum,
  Rückfragen und locationbezogene Shell-Prozesse. Ansichts-Requests lesen
  ausschließlich das Factory-Archiv und den Shell-Cache.
- Migration `189_session_navigation.sql` ergänzt native Zustände und Zeitstempel.
  Sie führt beide Schema-188-Varianten zusammen; Neuinstallationen legen die
  aktuellen Navigationstabellen direkt an.
  Beendete Subsessions bleiben erhalten; Fortsetzungen verwenden dieselbe Session-ID.
- Shell-Ausgabe wird ab dem gespeicherten nativen Cursor in 64-KiB-Seiten gelesen.
  Der Store sperrt den bisherigen Cursor und hängt eine Seite höchstens einmal an.
  `BYTEA` erhält auch NUL-Zeichen. Nach Neustarts werden laufende Prozesse und
  noch nicht vollständig gelesene Ausgaben aus dem Cache fortgesetzt.
- Serverrevisionen verhindern, dass verspätete Dialogantworten neuere Zustände
  zurücksetzen. Das Schließen eines Dialogs beendet ausschließlich die Ansicht.
- Desktop und Android zeigen Subsessions im Hauptbereich. Drafts und
  sessionbezogene Scrollpositionen bleiben erhalten; nur native Rückfragen und
  Freigaben können aus einer Subsession beantwortet werden.
- Die gemeinsame Regression `shared/session-navigation-yolo-739.json` prüft
  wiederverwendete Session-Identitäten bei Abschluss, Fortsetzung und Rückfragen.
  Zustandslose Rust-Tests und Android-Compose-Tests laufen ohne Factory-Dienste,
  Testdatenbank oder Benutzer-GUI.
