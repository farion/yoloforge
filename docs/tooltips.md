# Komplexe Info-Tooltips

## Gemeinsames Konzept

- Oben steht ein **fetter Titel**, darunter bei Bedarf die Identität bzw. Version.
- Mehrteilige Informationen folgen in **fett überschriebenen Themenabschnitten**.
  Zwischen den Abschnitten liegen 8 pt zusätzlicher Abstand.
- Leere Abschnitte entfallen. Text wird innerhalb einer bildschirmabhängigen
  Breite von höchstens 440 pt umgebrochen. Bestehende Statusfarben bleiben erhalten.
- Inhalte werden nicht als Markdown interpretiert: Nutzernamen, Beschreibungen,
  Fehlermeldungen und andere Originaltexte bleiben unverändert.
- Für Screenreader gibt es zusätzlich eine vollständige Klartextdarstellung.
- Desktop nutzt `design::InfoTooltip` bzw. dessen gemeinsame Titel-/Abschnittsfunktionen
  für zusammengesetzte Inhalte. Android nutzt `InfoTooltip` mit fetten Textspannen
  und Leerzeilen. Bereits vorhandene mobile Detailansichten bleiben Detailansichten.

## Liste: Wo erscheinen welche Informationen?

| Tooltip | Auftreten | Angezeigte Informationen / Abschnitte |
|---|---|---|
| **Provider-Kontingent** | Desktop: Seitenleiste unter „AI PROVIDER“, über einer Provider-Zeile. Android: dieselbe Provider-Zeile per langem Drücken bzw. Hover; Antippen öffnet die formatierten Details. | Titel: Zugangsname. Provider, optional Abo und Offline-Hinweis. **Kontingent:** alle Zeitfenster einschließlich modellspezifischer Bereiche, Restprozente und Zurücksetzungszeit. **Status:** Abfrageproblem, laufende Aktualisierung und letzter Abruf. **Fehler:** zusätzlicher Ladefehler, falls vorhanden. |
| **Factory-Verbindung** | Globaler Header über „Factory“; auch im Android-Verbindungsheader. | Name mit farbiger Verbindungs-Pill und Version. **Sync:** Projektabgleich, soweit vorhanden. **Ressourcen:** CPU-/RAM-Messwerte oder Hinweis auf veraltete Werte. **Aktivität:** laufende Arbeit, wartende Antworten und Queue. Leere Abschnitte entfallen. |
| **Runner-Verbindung** | Globaler Header über einem Runner; auch im Android-Verbindungsheader. | Vollständiger Runner-Name mit farbiger Verbindungs-Pill und Version. **Sync:** projektbezogener Abgleich. **Ressourcen:** CPU-/RAM-Messwerte oder Hinweis auf veraltete Werte. **Aktivität:** Release, laufende Arbeit, wartende Antworten und Queue; Offline-Werte als letzter Stand. **Hinweise:** gemeldete Runner-, OpenCode- und Arbeitsbereichsprobleme. Jeder vorhandene Abschnitt hat eine fette Überschrift und Abstand zum vorigen Abschnitt. |
| **Lokale Kopie** | Desktop: globaler Header über der lokalen Projektkopie. | Titel „Lokale Kopie“, Projektname als Status-Pill und **Sync** des lokalen Git-Abgleichs. |
| **Intent-Kachel** | Desktop und Android: über einer Intent-Kachel. | Nur Prompt-Vorschau (fünf Zeilen), **Abhängigkeiten** mit Referenz, Titel und Status (ersatzweise ID; „Keine“ bei leerer Liste) sowie große OpenCode-Box (bis zu zehn Zeilen, auch bei ausgeblendeter Inline-Vorschau). Bis 640 pt Inhaltsbreite, auf schmalen Bildschirmen angepasst. Keine Wiederholung von Referenz, Status, Tokens, Erklärung, Runner oder Modell der Kachel. Keine zusätzlichen Abfragen beim Hover. |
| **Intent-Fortschritt** | Desktop: Phasensymbole im Fuß einer Intent-Listenzeile. | **Phasen:** Eingereiht, Implementiert, Gereviewed, Integriert und Abgenommen, jetzt jeweils auf einer eigenen Zeile. Dazu der jeweilige Zustand, z. B. erfüllt, in Bearbeitung, offen, Nutzeraktion erforderlich oder Integration nicht nötig. |
| **Navigationszähler** | Desktop: Projektnavigation mit Statuszählern, etwa Intents und Agentenrollen. | Titel der Navigationsseite. **Status:** Anzahl je vorhandenem Zustand; Nullwerte bleiben ausgeblendet. |
| **Infrastructure-Knoten** | Desktop: Infrastructure, über Desktop-, Factory- und Runner-Karten. | Name und Version. **Status:** Verbindungszustand. Optional **Sync:** Abgleichzustand mit Erklärung. Optional **Kompatibilität:** Ergebnis und Begründung. **Details:** die bisherigen technischen Angaben einschließlich Aktivität. Optional **Ressourcen:** Messwerte und Ressourcenhinweise. Die mobile Infrastructure zeigt diese Informationen bereits direkt in Karten statt in einem Tooltip. |
| **Kompatibilität** | Desktop: Kompatibilitätsanzeige einer Infrastructure-Karte bzw. Symbol auf einer Verbindungslinie. | Auf der Karte: Ergebnis als Titel und vollständige Erklärung. Auf der Verbindung: beide Endpunkte als Titel; **Kompatibilität:** Ergebnis und Erklärung. |
| **Anhang-Metadaten** | Desktop: über Anhang-Vorschaubildern und Dateikacheln in Entwürfen und anderen gemeinsamen Anhang-Vorschauen. | Vollständiger Dateiname als Titel. **Datei:** die bisherigen Angaben zu Typ und Größe. Vorschau und Entfernen-Aktion bleiben unverändert. |
| **Factory-Skill** | Desktop: Factory-Settings → Skills, über dem gekürzten Skill-Namen. | Vollständiger Name und Skill-ID. **Beschreibung:** vollständige Skill-Beschreibung. Factory-Settings existieren nur auf Desktop. |
| **Claude-Models** | Desktop: Factory-Settings → Model Provider, über dem Status eines Claude-Zugangs. | Zugangsname und Runner-/Ladezustand. **Models:** die vollständige Liste der gemeldeten Modelle. |
| **Projektwert überschreibt Factory-Wert** | Desktop und Android: Projektwerte-Tabelle, über dem Schlüssel eines überschreibenden Eintrags. | Vollständiger Schlüssel. **Gültigkeit:** „Überschreibt Factory-Eintrag“. Normale Schlüssel und Werte bleiben reine Volltext-Tooltips. |

## Bewusst unverändert

Kurze Aktionshinweise, Sperrgründe, einzelne Statusbeschreibungen, Internet-Hinweise
und reine Volltexte gekürzter Namen, Prompts, Logs, URLs, Commit-IDs oder nativer
OpenCode-Inhalte erhalten keine künstlichen Zwischenüberschriften.
Das gilt auch für native Tool-Aktivitätsvorschauen. Es werden keine Originaltexte
umgeschrieben oder Informationen entfernt.
