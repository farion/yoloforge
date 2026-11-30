# Gemeinsamer Git-Projektstand

`factoryd` hält je Projekt einen bestätigten Commit des Basisbranches und
bewahrt beobachtete Commits in einem Bare Repository neben der SQLite-Datei
auf. **Das Verzeichnis `<SQLite-Datei>.project-sync/` gehört zur
Datensicherung der Factory.** `factoryd` und die Runner benötigen Git.

- Runner beobachten konfigurierte Projektordner, bisherige lokale Spiegel und
  Factory-Merges im Hintergrund. Externe HTTPS- und SSH-Quellen werden separat
  lesend abgefragt. Die Synchronisierung führt keinen Push und keinen Tag aus.
- Jeder Online-Runner mit bestätigtem lokalem Commit kann neue Intents
  übernehmen. Der Scheduler bevorzugt bei mehreren geeigneten Runnern den
  weniger ausgelasteten. Auf andere Runner muss er nicht warten. Projektpfade
  sind Quellen oder optionale Checkouts, keine Ausführungsmodi.
- Ein Worktree startet auf dem bestätigten Commit, nicht auf der momentanen
  Spitze eines lokalen Branches. Laufende Intents und ihre Worktrees bleiben
  beim bisherigen Runner. Die Synchronisierung überträgt weder offene Änderungen
  noch Intent-Branches.
- Widersprüchliche Stände erscheinen in der Inbox. Bereits bekannte gemeinsame
  Stände bleiben verfügbar; ohne einen solchen Stand wird beim Umstieg der
  eindeutige gemeinsame Git-Vorfahre verwendet. Gibt es keinen eindeutigen
  Vorfahren, muss zuerst ein Stand gewählt oder ein Merge übernommen werden.
- Die Inbox kann einen Stand auswählen oder die Stände zusammenführen, wenn Git
  keine Dateikonflikte meldet. Unvereinbare Dateiänderungen können lokal gemergt
  und auf dem Basisbranch committet werden; der neue Commit wird erkannt.
  Ein abgewählter lokaler Commit bleibt als `refs/yoloforge/sync-backups/<oid>`
  erhalten, wenn der saubere, unveränderte Checkout automatisch angeglichen
  werden kann. Ansonsten bleibt der Checkout unangetastet.

Server, Runner und Desktop sollten gemeinsam aktualisiert werden. Projekte
wechseln beim ersten Kontakt mit einem synchronisierenden Runner auf den neuen
Pfad. Ältere Runner, die den bestätigten Projektstand nicht quittieren können,
erhalten danach keine neuen synchronisierten Intents. Bestehende Worktrees
werden bei der Umstellung nicht verschoben.

Projekt-Bundles werden beim Upload und Download über temporäre Dateien
gestreamt. Für den Erstimport und den Erstabgleich neuer Runner gibt es keine
Factory-Gesamtgrößengrenze; Server und Runner brauchen ausreichend freien
Speicherplatz für die temporären Bundles und die Git-Objekte. Ein vorgeschalteter
Reverse Proxy darf Uploads nicht auf eine kleinere Größe beschränken.
