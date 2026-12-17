# Automatische Runner-Auswahl für Intents

Die Factory prüft zuerst, welche Runner für einen neuen Implementierlauf einen nutzbaren Projektstand, die benötigte Modellunterstützung und alle erforderlichen MCPs haben. Ein kompatibler schwächerer Runner kann übernehmen, wenn kein stärkerer kompatibler Runner bereit ist. Eine feste Intent-Zuordnung bleibt fest; laufende und bestehende native Sessions werden deswegen nicht verschoben.

Unter geeigneten Runnern gewinnt die höhere geschätzte Kapazität für parallele Builds: die gemeldete logische CPU-Anzahl, begrenzt auf etwa eine CPU pro 2 GiB Gesamtspeicher. Danach entscheiden Gesamtspeicher, CPU-Anzahl, weniger aktive Sessions im Projekt und schließlich die Runner-ID. Momentane CPU- oder RAM-Auslastung verändert den Hardwarewert nicht. Runner ohne Hardwaredaten kommen weiterhin infrage.

Wenn ein Projekt optionale MCPs freigibt, prüft das Modell den Intent-Text im selben kurzen Aufruf, der auch den Titel erstellt. Es kann nur MCPs aus dieser Projektfreigabe auswählen; explizite Auswahlen und Pflicht-MCPs bleiben bestehen. Ist zum Beispiel Blender nur auf einem Windows-Runner aktiviert, wartet ein Intent, der Blender benötigt, bis ein passender Runner bereit ist. Eine bloße Erwähnung von Blender soll den Intent nicht an Windows binden.

## Projekt-Automation bleibt unabhängig

Integrator und neue Project-Engineer-Kontexte laufen auf dem Factory-Executor, unabhängig vom Intent-Parallelitätslimit. Die Integrator-Validierung wird von einem verbundenen Runner mit Validierungsunterstützung abgeholt: Ein lokaler Projekt-Checkout und freie Intent-Slots sind dafür nicht erforderlich. Der Runner lädt den unveränderlichen Kandidaten in einen temporären Checkout. Nach Verbindungsverlust läuft die 30-Sekunden-Lease ab; ein neuer Versuch mit neuer Lauf-ID kann von einem anderen Runner übernommen werden. Verspätete Ergebnisse des alten Versuchs können diesen nicht abschließen.

Isolierte Agent-Worktrees und ihre Vorbereitung warten nicht auf laufende Intents. Dieselbe Session, derselbe Worktree, überlappende Pfade und konkurrierende Ziel-Git-Operationen bleiben geschützt. Bei Projekten ohne Factory-Synchronisierung wird der aktive Quell-Runner auch ohne neue Intents geprüft und bei Ausfall durch einen geeigneten verbundenen Runner ersetzt.

Automatische rein lesende Auswertungen von Orchestrator, Supervisor und Memorizer werden nach Runner-Verbindungsverlust beendet und neu eingeplant. Das gilt nicht für Implementierungen, Reviews, manuelle Turns oder schreibende Engineer-/Integrator-Sessions; deren Arbeitsstände werden nicht blind wiederholt.
