# Automatische Runner-Auswahl für Intents

Die Factory prüft zuerst, welche Runner für einen neuen Implementierlauf einen nutzbaren Projektstand, die benötigte Modellunterstützung und alle erforderlichen MCPs haben. Ein kompatibler schwächerer Runner kann übernehmen, wenn kein stärkerer kompatibler Runner bereit ist. Eine feste Intent-Zuordnung bleibt fest; laufende und bestehende native Sessions werden deswegen nicht verschoben.

Unter geeigneten Runnern gewinnt die höhere geschätzte Kapazität für parallele Builds: die gemeldete logische CPU-Anzahl, begrenzt auf etwa eine CPU pro 2 GiB Gesamtspeicher. Danach entscheiden Gesamtspeicher, CPU-Anzahl, weniger aktive Sessions im Projekt und schließlich die Runner-ID. Momentane CPU- oder RAM-Auslastung verändert den Hardwarewert nicht. Runner ohne Hardwaredaten kommen weiterhin infrage.

Wenn ein Projekt optionale MCPs freigibt, prüft das Modell den Intent-Text im selben kurzen Aufruf, der auch den Titel erstellt. Es kann nur MCPs aus dieser Projektfreigabe auswählen; explizite Auswahlen und Pflicht-MCPs bleiben bestehen. Ist zum Beispiel Blender nur auf einem Windows-Runner aktiviert, wartet ein Intent, der Blender benötigt, bis ein passender Runner bereit ist. Eine bloße Erwähnung von Blender soll den Intent nicht an Windows binden.
