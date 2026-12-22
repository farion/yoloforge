# Automatische Runner-Auswahl für Intents

## Chat-Runner mit `--no-intents`

Ohne Zusatzparameter bleibt jeder Runner ein normaler Ausführungsrunner.
`factory-runner … --no-intents` meldet dagegen eine verbindliche Startregel:
Die Factory vergibt diesem Runner keine neuen Intent-, Review-, Integrations-,
Release- oder Integrationsprüfaufträge, auch nicht als Failover oder über direkte
API-Zuweisung. Chats, ihre bisherigen Tools und der Projekt-Sync bleiben aktiv.
Die Registrierung speichert die Regel dauerhaft; ein Factory-Neustart hebt sie
nicht auf. Erst eine neue Registrierung ohne den Schalter erlaubt neue Aufträge.

Bereits zugewiesene Intent-Arbeitsbereiche dürfen ihren Auftrag einschließlich
erforderlicher Folgeschritte fertigstellen. Neue Reviews wechseln auf einen
geeigneten Ausführungsrunner. Bereits laufende Reviews, Prüfungen und Releases
werden nicht abgebrochen. Ohne geeigneten Ausführungsrunner warten neue Intents
und starten später automatisch.

Chats auf diesem Runner erhalten den Hinweis, standardmäßig keine Builds oder
Tests auszuführen. Ein ausdrücklicher Nutzerauftrag darf das übersteuern; es
werden keine zusätzlichen Tools gesperrt. Gewünschte Änderungen an Validierungs-,
Build-, Test-, Release- und Deployment-Skripten sowie ihrer Konfiguration erledigt
der Chat direkt, ohne deswegen einen Intent vorzuschlagen. Release-Ausführung
und Deployment bleiben vom Bearbeiten ihrer Skripte getrennt.

`scripts/cleanup-deployment-cache.py` zeigt standardmäßig nur entbehrliche
Deployment-Caches an; `--apply` bereinigt sie. Aufbewahrung: mindestens sieben
Tage und die zwei neuesten Uploads/Downloads beziehungsweise Server-Images;
alle von Containern verwendeten Images bleiben erhalten. Ungenutzter Docker-
Build-Cache wird erst nach sieben Tagen und unter Beibehaltung von 2 GB
bereinigt. Arbeitsbereiche, Git-Historien, Datenbanken, Releases und Backups
werden nicht durchsucht oder gelöscht. Die Bereinigung gehört in einen
Hintergrund-Timer, niemals in einen Ansichts-Request.

Die Factory prüft zuerst, welche Runner für einen neuen Implementierlauf einen nutzbaren Projektstand, die benötigte Modellunterstützung und alle erforderlichen MCPs haben. Ein kompatibler schwächerer Runner kann übernehmen, wenn kein stärkerer kompatibler Runner bereit ist. Eine feste Intent-Zuordnung bleibt fest; laufende und bestehende native Sessions werden deswegen nicht verschoben.

Unter geeigneten Runnern gewinnt die höhere geschätzte Kapazität für parallele Builds: die gemeldete logische CPU-Anzahl, begrenzt auf etwa eine CPU pro 2 GiB Gesamtspeicher. Danach entscheiden Gesamtspeicher, CPU-Anzahl, weniger aktive Sessions im Projekt und schließlich die Runner-ID. Momentane CPU- oder RAM-Auslastung verändert den Hardwarewert nicht. Runner ohne Hardwaredaten kommen weiterhin infrage.

Wenn ein Projekt optionale MCPs freigibt, prüft das Modell den Intent-Text im selben kurzen Aufruf, der auch den Titel erstellt. Es kann nur MCPs aus dieser Projektfreigabe auswählen; explizite Auswahlen und Pflicht-MCPs bleiben bestehen. Ist zum Beispiel Blender nur auf einem Windows-Runner aktiviert, wartet ein Intent, der Blender benötigt, bis ein passender Runner bereit ist. Eine bloße Erwähnung von Blender soll den Intent nicht an Windows binden.

## Projekt-Automation bleibt unabhängig

Integrator und neue Project-Engineer-Kontexte laufen auf dem Factory-Executor, unabhängig vom Intent-Parallelitätslimit. Die Integrator-Validierung wird von einem verbundenen Runner mit Validierungsunterstützung abgeholt: Ein lokaler Projekt-Checkout und freie Intent-Slots sind dafür nicht erforderlich. Der Runner lädt den unveränderlichen Kandidaten in einen temporären Checkout. Nach Verbindungsverlust läuft die 30-Sekunden-Lease ab; ein neuer Versuch mit neuer Lauf-ID kann von einem anderen Runner übernommen werden. Verspätete Ergebnisse des alten Versuchs können diesen nicht abschließen.

Isolierte Agent-Worktrees und ihre Vorbereitung warten nicht auf laufende Intents. Dieselbe Session, derselbe Worktree, überlappende Pfade und konkurrierende Ziel-Git-Operationen bleiben geschützt. Bei Projekten ohne Factory-Synchronisierung wird der aktive Quell-Runner auch ohne neue Intents geprüft und bei Ausfall durch einen geeigneten verbundenen Runner ersetzt.

Automatische rein lesende Auswertungen von Orchestrator, Supervisor und Memorizer werden nach Runner-Verbindungsverlust beendet und neu eingeplant. Das gilt nicht für Implementierungen, Reviews, manuelle Turns oder schreibende Engineer-/Integrator-Sessions; deren Arbeitsstände werden nicht blind wiederholt.
