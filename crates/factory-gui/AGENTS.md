# Verbindliche GUI-Designregeln

Einstellungsformulare folgen „Default-Modelle“: Label direkt über dem Eingabefeld,
8 pt zusätzlicher Abstand zum nächsten Feld über `design::settings_field`.
Bei bedingten Feldern passt sich die Dialoghöhe in beide Richtungen an; bei
Platzmangel scrollt nur der Inhalt. „Speichern“ bleibt unten rechts.
Zwischen einer Trennlinie und den Buttons der Einstellungs-Fußzeile liegen
mindestens 12 pt Abstand; den Platz zentral über `design::settings_footer` reservieren.
Factory-Settings enthalten Model Provider, Default Models, Skills,
MCPs, Geräte/Zugänge und eine lokale Sprachansicht. Keine separaten Einladungs-, Widerruf-, Desktop-Meldungs-
oder Zustellungsbereiche. Geräte zeigen aktive Zugänge ohne technische Rohdaten;
Widerrufen erfolgt am Eintrag mit Bestätigung. Der Zustellungsabgleich läuft
automatisch mit derselben Factory; das Log enthält nur technische Details.

Statusmeldungen nennen das tatsächliche Ergebnis, den nächsten laufenden
Schritt oder den konkreten Blocker. Keine leeren Formulierungen wie
„Merge nicht bestätigt“; wenn ein Ereignis keinen dieser Zustände belegt,
keinen Merge-Status daraus ableiten.
„Ungeklärt“ ist in sämtlichen selbst formulierten Texten verboten — immer,
ohne Ausnahme: in Antworten, Erklärungen, Statusbezeichnungen und
Zustandsmeldungen, einschließlich Kombinationen wie „Ausgang ungeklärt“, „Zustellung
ungeklärt“ und „Beendigung ungeklärt“. Auch keine pauschale Übersetzungsfloskel
als Ersatz. Immer den tatsächlich belegten Zustand und den konkreten nächsten
Schritt nennen. Native Originaltexte im Verlauf bleiben unverändert sichtbar.

Die vom Nutzer festgelegten Regeln gelten für alle neuen und überarbeiteten
Oberflächen dieser Crate. Bestehendes Dark Theme erhalten. Die gesamte GUI
unterstützt English und Deutsch über `src/i18n.rs` und `locales/messages.json`;
neue GUI-Texte mit `crate::tr!` einbinden. Sprachwahl lokal pro Gerät:
Auto (deutsche Systemsprache → Deutsch, sonst English), English, Deutsch.
Übernahme nach bestätigtem Speichern ohne Neustart. Nutzerdaten, Modellantworten,
Logs und Protokollwerte nicht übersetzen. Auch auf Deutsch heißen Aufgaben
Intent/Intents; Factory, Runner, Agent-Namen und Fachbegriffe wie Settings,
Models, Provider, Skills, Sessions und Tools bleiben englisch.

- **Textfelder:** ausgewogener Innenabstand, auch links/rechts. Standard 13 pt
  horizontal und 11 pt vertikal statt des knappen egui-Standards.
  Zentrale Konstruktoren in `src/design.rs` verwenden, einschließlich
  Suche, Zugangsdaten, Prompt, Zahlen-/JSON-Texte und mehrzeilige Eingaben.
  Platzhalter und Beispieltexte in leeren Feldern immer grau und kursiv über
  `design::input_hint` an `.hint_text(...)` übergeben. Tatsächliche Feldwerte
  bleiben normal formatiert.
  Strg+C muss markierten Text auch an andere native Wayland-Anwendungen liefern;
  leere Kopierausgaben dürfen bestehende Zwischenablageinhalte nicht löschen.
- **Listen sind Listen, keine Ansammlung von Buttons.** Gleichrangige Zeilen
  belegen dieselbe volle Breite. Labels linksbündig; Zähler innerhalb der Zeile
  rechts. Keine unterschiedlich langen Buttonflächen abhängig vom Text oder Badge.
  Navigation nutzt ruhige Zeilen mit Hover-/Auswahlmarkierung. Aktionsbuttons
  (z. B. „+ Aufgabe“) bleiben klar unterscheidbar.
- **Checkboxen:** GUI-weit mindestens 12 pt Abstand zwischen Kästchen und
  Beschriftung, zentral über `style.spacing.icon_spacing`.
- **Textkürzungen:** GUI-weit jede gekürzte Anzeige mit Ellipse „…“ kennzeichnen.
  Gilt für Prompt-Zusammenfassungen, Titel, Menüs, IDs und passive Textvorschauen.
  Originaltexte und editierbare Inhalte nicht verändern; lange Volltexte bleiben
  durch Umbruch oder Scrollen erreichbar.
  Titel in Aufgaben-, Fragen-, Session-, Runner- und Diagnoselisten sowie in der
  OpenCode-Sidebar und im OpenCode-Inhaltskopf sind einzeilig mit Ellipse.
  Volltexte bleiben per Tooltip bzw. Anzeige erreichbar; Dialoginhalte und
  OpenCode-Verlauf werden nicht auf eine Zeile beschränkt.
  Overview-Kacheltitel werden vollständig mehrzeilig umgebrochen; ihre
  Texthöhe bestimmt die Kachelhöhe einschließlich der fett gesetzten Referenz.
  Ausnahme: Schmale OpenCode-Tabs und Runner-Namen im globalen Header blenden
  bei Kürzung die letzten fünf sichtbaren Zeichen ohne Ellipse aus. Der
  vollständige Titel bzw. Name bleibt im Tooltip; den Status zeigen Icons.
  Die OpenCode-Vorschau in der Overview zeigt unter dem Agentennamen die
  letzten drei nicht leeren Verlaufszeilen und schneidet sie rechts ohne
  Umbruch oder Ellipse ab.
- **Dialoge:** ausreichend Abstand zum Fensterrand (32 pt Zielabstand) und
  umlaufender Innenabstand (24 pt). Gemeinsame Kopfzeile mit Titel und gut
  erreichbarem Schließen-X oben rechts: Die sichtbare Glyphe (nicht ihre
  Klickfläche) schließt rechts mit der Inhaltskante ab, hat nach oben denselben
  Abstand und ist vertikal auf der Titelzeile ohne Unterlängen zentriert.
  Lange Inhalte scrollen innerhalb des
  verfügbaren Raums; Kopfzeile und Schließen bleiben sichtbar. X/Escape darf
  keine Arbeit beenden oder Entwürfe verwerfen.
- **Kurze Bestätigungen:** Für „Intent löschen“ höchstens 440 pt Inhaltsbreite
  (zuzüglich Innenabstand). Umgebrochener Text bestimmt die Höhe; keine feste
  oder minimale Dialoghöhe aus der Fensterhöhe ableiten. Die Aktionszeile
  rechtsbündig mit `design::dialog_footer` direkt hinter Text und Trennlinie
  platzieren, nicht über einen Füllabstand am unteren Fensterrand. Nur bei
  Überlauf den Text vertikal scrollen; Kopf und Aktionen bleiben außerhalb.
  Geometrietests prüfen ab dem ersten sichtbaren Frame die tatsächliche
  Dialoggröße und den Abstand Text–Buttons auf kleinem und großem Fenster,
  nicht nur, ob die Buttons sichtbar sind.
- **Aufgabendialog:** nur ein Scrollbereich für den gesamten Inhalt, kein
  verschachtelter Aufgaben- oder Prompt-Scrollbereich. Draft-Fenster zeigen
  und laden keinen Verlauf. Historie anderer bestehender Aufgaben direkt
  unter dem Prompt mit Zeitstempeln anzeigen; Fehler rot,
  Warnungen gelb und Erfolg grün. Standardformular bei ausreichender Fensterhöhe
  ohne Scrollen vollständig anzeigen. Prompt im
  OpenCode-Stil: dezente dunkle Fläche, linke blaue 6-pt-Linie, Monospace in
  CLI-Schriftgröße, deutlich ausgegrauter Platzhalter, keine Kontext-/Längenzeile.
  Bilder/Dateien per Drag-and-drop anpinnen und oberhalb des Textfelds als
  kompakte, gleich große Vorschauen nebeneinander mit Umbruch
  anzeigen. Bilder direkt darstellen, Textdateien als begrenzte, passive
  Textvorschau in gleicher Größe; sonst Dateisymbol. Entfernen-X oben rechts
  auf der Vorschau, Dateiname/Typ/Größe nur im Hover-Tooltip.
  Nach dem Anpinnen eines Anhangs erhält das Promptfeld wieder den Fokus.
  Der Dialog wächst mit dem Inhalt bis zur verfügbaren Fensterhöhe, erst dann scrollt der Inhalt.
  Unter der Trennlinie stehen die Optionen und die Aktionszeile außerhalb des
  Scrollbereichs. Die Optionen sind standardmäßig ausgeblendet und zweizeilig:
  oben die breite Modellauswahl („Default (<Modell / Provider>)“ ohne Begleittext)
  und Zuordnung („Auto Runner“), darunter Projektwissen, Phosphor-Dateiauswahl
  und MCPs. Sind weder Modellwahl noch Zuordnung verfügbar, entfällt die obere
  Zeile. Kein Einfügen-Icon; Strg+V bleibt verfügbar.
  Ein kleiner Phosphor-Reglerbutton links in der Aktionszeile blendet beide
  Optionszeilen einschließlich der Trennlinie vor der Aktionszeile ein und aus.
  Direkt rechts daneben bleibt die Checkbox „Grill me“ sichtbar.
  Gespeicherte Intent-Entwürfe haben kein Drei-Punkt-Menü auf der Kachel.
  Ein Papierkorb links in der Aktionszeile des Entwurfs öffnet die Löschbestätigung.
  Die Aktionszeile enthält rechtsbündig genau einen Aktionsbutton, direkt
  links daneben „Nicht schließen“ und „Entwurf“ als dauerhaft gespeicherte
  Checkboxen. Ihr Zustand bestimmt den Buttontext („Einreihen“, „Einreihen & neu“,
  „Entwurf“, „Entwurf & neu“). Offline sind „Entwurf“ und „MCPs“ ausgeblendet;
  „Nicht schließen“ bleibt mit einem Button („Lokal vorbereiten“ oder
  „Vorbereiten & neu“). Modellnamen immer als „Modell / Provider“ anzeigen.
  Der Aktionsbutton bleibt bei allen Textvarianten 200 pt breit; zwischen
  den Checkboxen und zum Button liegen jeweils 24 pt Abstand.
   „Einreihen“ schließt nach Serverbestätigung;
   „Einreihen & neu“ öffnet einen leeren Auftrag im selben Projekt. Die
   Bestätigung erscheint als Toast, nicht im Dialog. Zuordnung für neue
  Intents bietet „Auto Runner“ als Standard und registrierte Runner nach Namen.
  Während der Übertragung deckt ein Overlay den gesamten Dialog ab und zeigt
  einen mittigen Spinner. Keine Inline-Ladeanzeige.
  Beim Öffnen zur Bearbeitung blockiert bis zur Serverantwort ein Overlay das
  gesamte Fenster. Nur ein mittiger Spinner, kein Zwischendialog.
  Im Promptfeld löst Enter die aktuelle Sendeaktion aus; Shift+Enter fügt
  einen Zeilenumbruch ein. Das gilt auch für die OpenCode-Session-Promptleiste.
  Das geöffnete Zuordnungsmenü nutzt gleich breite, mehrzeilige Auswahlzeilen:
   Titel in normaler Schriftgröße umbrechen; einzeilige Optionen vertikal
   zentrieren. Status als separate farbige Pill anzeigen, bei mehrzeiligen
   Titeln oben rechts.
  Freigabe bleibt ausdrücklich über „Einreihen“.
  Die MCP-Auswahl steht nur hinter dem Button „MCPs“ in der zweiten Optionszeile
  und öffnet ein Menü mit Checkboxen. Bei neuen Aufgaben sind
  alle vom Projekt freigegebenen MCPs vorausgewählt; Abwahlen bleiben im
  Entwurf erhalten. Die Session-Promptleiste bekommt keine MCP-Auswahl.
- **Icons:** Phosphor über `egui-phosphor` verwenden. Keine Emoji oder zufälligen
  Unicode-Zeichen als Icon-Ersatz. Icon-Aktionen erhalten lokalisierte Tooltips und
  zugängliche Namen. Icons nur einsetzen, wenn sie eine Funktion unterstützen.
  Die Statusuhr für Wartezustände ist im oberen Intent-Tab und in allen
  Phasen-Tabs zunächst blau und nach der Grenze im gemeinsamen Statusvertrag gelb;
  Compaction-Abgleichen bleibt blau. Auswahl und Farbe ändern das ruhende Uhrsymbol nicht.
- **Handlungsbedarf:** Wiederherstellungsaktionen und Factory-Rückfragen am
  betroffenen Intent anzeigen. Native OpenCode-Fragen bleiben in der Session.
  Fehlerdetails und Wiederherstellungsaktionen gehören in den scrollbaren
  Intent-Tab, nicht als zusätzlicher Block über einem Phasenverlauf.
- Gemeinsame Abstände und Komponenten zentral ändern und mit Geometrie- und
  Interaktionstests absichern, statt einzelne Ansichten unterschiedlich zu stylen.
- Toasts nutzen die Statusfarben der Pills: Erfolg grün, Fragen und Hinweise
  mit Handlungsbedarf lila, allgemeine Warnungen gelb, Fehler rot und Informationen blau. Bei zugehörigem
  Projekt mit Logo steht dieses links im Toast; globale Toasts haben kein Logo.
- **Hover und Linien:** Neutrale Buttons, Tabs und Menüs verwenden die Hoverfarbe
  aus `design::HOVER_FILL`. Blaue Primary Buttons einschließlich der Plus-Buttons
  für Chats und Intents hellen bei Hover ihr Blau leicht auf. Buttons haben keine
  Rahmenlinie. Horizontale/vertikale Trennlinien und neutrale Flächenrahmen
  verwenden `design::SEPARATOR_COLOR`: hellerer Ton der Hintergrundfarbe,
  kein neutrales Framework-Grau. Statusfarben und Fokusakzente bleiben erhalten.
- **Ticketnummern:** In Intentkacheln stehen Serverreferenzen wie `WOAI-1`
  fett vor dem normal gesetzten Titel: `WOAI-1: Titel`. Ohne Nummer entfällt der
  Doppelpunkt. Die Status-Pill enthält nur den Status und optional dessen Icon.
  Jede Chat- und Intentkachel hat eine eigene Tokenzeile ohne graue Pill;
  vorhandene Diff-Zeilenzahlen folgen als grünes `+` und rotes `-`.
  Alle Texte in Chat- und Intentkacheln verwenden die kleine Kachelschrift
  (12 pt), einschließlich Titel, Status, Tokenzeile und Vorschau.
  Statuserklärungen ohne Zusatzinformation gegenüber der Status-Pill entfallen
  mitsamt ihrem Zeilenabstand.
  Die Statistikerfassung bleibt unverändert.
  Außerhalb von Kacheln bleiben neutrale Referenz-Pills möglich.
  Keine clientseitig erfundenen Nummern oder Änderungen an Prompttexten.
  Buttons und Pulldowns zeigen bei Hover den Hand-Cursor; obere Tabs haben
  genau einen Titel-Tooltip (das Schließen-X hat seinen eigenen Aktionshinweis).
- **OpenCode-Ansicht:** CLI-artiger, durchgehender Monospace-Verlauf über die
   verfügbare Breite mit 14 pt Schrift für Text, Toolausgaben und Patch-Code;
   gemeinsam über `CLI_FONT_SIZE` steuern, ohne die übrige GUI zu verkleinern.
   Sessions öffnen immer direkt im Tab; ein vorhandener Tab wird wiederverwendet.
   Session-Auswahl und Löschen alter Agenten-Sessions stehen oben rechts im Inhaltskopf.
   Phasen-Tabs stehen direkt unter dem Inhaltskopf, nicht im Kopfmenü.
   Die letzte Tab-Zeile schließt bündig mit der Unterkante der Kopffläche ab.
  Markdown und Code rendern, Nutzernachrichten mit linker
  Akzentlinie, kompakte benannte Toolzeilen. Keine schmalen Archivkarten und
  keine Rohdaten-/Exportknöpfe pro Nachricht im normalen Lesefluss. Technische
   Details und Archivoptionen bleiben in Verwaltungsmenüs erreichbar. Native Lesedarstellung,
   kein Terminal. In aktiven Factory-Arbeitssessions bleibt die Promptleiste
   sichtbar. Erst das Absenden übernimmt die Session; ein bereits laufender
   Turn wird nicht abgebrochen. Prompts mit Anhängen gehen danach in dieselbe
   OpenCode-Session, ohne einen neuen Intent zu erzeugen. Runner,
   MCPs und Modell werden geerbt. Direkt unter der Promptbox stehen links
   dauerhaft die OpenCode-Punkte, daneben Modell und Runner, rechts „Senden“.
   Eingabefehler der Session-Promptleiste erscheinen als Toast statt unter der Promptbox.
   Die Punkte animieren bereits beim Absenden eines Prompts oder einer Antwort.
   Bei nachgewiesenem Abschluss oder beim Warten auf Nutzerinput bleiben sie dunkel.
   „An Factory übergeben“ steht im Kopfmenü und bei übergabebereiten manuellen
   Sessions zusätzlich als Link unter der Promptbox. Beim Absenden eines
   weiteren Prompts verschwindet der Link bis zum erfolgreichen Abschluss.
   Die Übergabe startet den Review beim
   nächsten Scheduler-Lauf ohne Bestätigungsdialog.
   Im Verlauf bleiben Übergabestatus und relevante Hinweise sichtbar; interne
   OpenCode-Anfrage und Factory-Entscheidung erscheinen nicht im Übergabeblock.
  Gesendete Prompts sofort als Nutzernachricht im Verlauf anzeigen; ihren
  Zustellstatus kenntlich machen und sie durch die echte Archivnachricht ersetzen.
  CLI-Zeilen ohne zusätzlichen vertikalen Widgetabstand rendern. Keine vertikalen
  Pixel-Polster an Nachrichten: zwischen Nachrichten genau eine Leerzeile in
  tatsächlicher Monospace-Zeilenhöhe, sonst normale Folgezeilen. Keine Fußzeilen
  mit Agent oder absoluten Output-Tokenzahlen und keine Nachrichtenmenüs im
  Lesefluss. Unter abgeschlossenen Antworten dezent Modell, Dauer und tok/s
  anzeigen, soweit die Nachricht die Daten enthält.
  Eingaben erhalten oben und unten jeweils eine hinterlegte Leerzeile in echter
  Monospace-Zeilenhöhe. Der Marker ist 6 pt breit und hat exakt dieselbe
  obere und untere Kante wie der Hintergrund. Nutzereingaben bleiben auch mit
  ergänzten Factory-Anweisungen blau; Factory-Aufträge erhalten petrolfarbene Marker.
  Petrol kennzeichnet Factory-Herkunft, Lila ausschließlich Nutzerinteraktion.
  Übergabeblöcke stehen nach der Abschlussantwort und tragen ihren petrolfarbenen
  Marker rechts; der native Toolaufruf bleibt unverändert an seiner Stelle.
  Auch Eingaben haben kein Menü.
   In der OpenCode-Ansicht kein „Ansicht und Archiv“-Button; Archivexport und
   technische Details gehören in die Verwaltungsmenüs.
  Toolblöcke dezent grau hinterlegen, Aufruf und Ausgabe in Grautönen. Keine
  Originaldaten, Eingabe-/Ausgabeüberschriften oder Menüs im
  Toolblock. Zwischen Aufruf und Ausgabe höchstens eine echte Leerzeile.
  Aufeinanderfolgende Tool-Aktivität in standardmäßig eingeklappten Gruppen
  mit Zählern anzeigen (`+` geschlossen, `-` offen). Bei Hover oder Fokus
  wird nur die graue Gruppenbeschriftung weiß; kein zusätzlicher Hintergrund.
  Beim Aufklappen bis zum Ende der geöffneten Gruppe scrollen, falls es nicht
  bereits sichtbar ist. Nicht ans Ende des Verlaufs springen.
  In offenen Gruppen steht jeder Tool Call als eigener, nicht einzeln
  klappbarer Block. Vor dem
  Aufruf steht `$` statt eines Pfeils. Oben/unten jeweils eine hinterlegte
  Leerzeile in Monospace-Zeilenhöhe.
  Tool- und Eingabeblöcke haben exakt dieselbe linke Kante und volle Breite.
  Im Verlauf verschiebt Ziehen mit der Maus nicht die Ansicht. Ziehen einer
  Textauswahl über den oberen oder unteren Rand scrollt weiter und erhält die
  Auswahl. Mausrad und Scrollleiste bleiben nutzbar.
  Tool-, Prompt-, Antwort- und Codeblöcke zeigen bei Hover oben rechts eine
  Kopieraktion; sie kopiert den Blocktext unabhängig vom sichtbaren Abschnitt.
  Patches mit sprachabhängigen Syntaxfarben und Zeilennummern rendern;
  Hinzufügungen/Entfernungen mit eigener Zeilenhinterlegung markieren. Textdateien
  schlicht darstellen, aber ihre Änderungen ebenfalls hervorheben.

Tests dürfen keine zuvor gestoppten Factory-Dienste oder Benutzer-GUIs starten.
Für diese Regeln reichen zustandslose egui-Render-/Interaktionstests.

Die native Fensteranbindung nutzt SDL3 statt eframe/winit. Unter Wayland nativ
bleiben, keinen XWayland-Zwang oder stillen X11-Fallback einbauen. Drag-Eintritt
und -Abbruch müssen sichtbar werden; Datei-Drops einmalig in den offenen lokalen
Aufgabenentwurf übernehmen. Native Ereignisübersetzung zustandslos testen.
