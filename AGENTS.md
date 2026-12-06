# Dauerhafte Nutzerregeln

- Intents dürfen nicht still stehen bleiben: Entweder es gibt einen
  tatsächlichen Weg zur Weiterverarbeitung oder die Inbox nennt den Blocker
  und mindestens eine konkrete Lösung. Ein bloßer Wartestatus ist keine Lösung.
- Implementer liefern den Arbeitsstand für den Review. Sie mergen nicht und
  schreiben nicht in den Zielbranch. Ein Merge ist Aufgabe des Mergers.
- Geprüfte Änderungen immer als Merger nach `main` integrieren, auch ohne
  beauftragten Rollout. Nicht beim isolierten Arbeitsstand stehen bleiben.
  Integration allein ist keine Freigabe für Tagging oder Rollout.
- Bei einem beauftragten Rollout den geprüften Stand immer zuerst als Merger
  nach `main` zurückintegrieren, danach regulär taggen und erst dann ausrollen.

## Verbindlicher Intent-Zustand und Client-Parität

- **Verbotene Formulierung — immer:** Niemals „ungeklärt“ in selbst formulierten
  Texten verwenden: weder in Antworten, Erklärungen, Statusbezeichnungen noch
  Zustandsmeldungen. Ohne Ausnahme und auch nicht in Kombinationen
  wie „Ausgang ungeklärt“, „Zustellung ungeklärt“ oder „Beendigung ungeklärt“.
  Ebenso keine anderssprachige pauschale Ersatzfloskel. Stattdessen den konkret
  belegten Zustand benennen: Was ist passiert, welcher Dienst oder Nachweis fehlt,
  was läuft tatsächlich weiter oder welche konkrete Aktion ist erforderlich?
  Unterschiedliche Ursachen nicht hinter einer vagen Sammelbezeichnung verstecken.
  Keine Erfolge, Fehler oder erneuten Ausführungen erfinden, um einen Status
  loszuwerden. Native Originaltexte im Verlauf nicht umschreiben oder verändern.
- **Eine fachliche Wahrheit.** Intents haben einen eindeutigen, typisierten
  fachlichen Zustand. Statusanzeige, erlaubte Aktionen, Filter, Archivierung
  und Overview-Zuordnung werden daraus abgeleitet. Ablaufnotizen und andere
  Freitexte dürfen den Zustand nur erläutern, niemals steuern oder ersetzen.
- **Android und Desktop-GUI verwenden vollständig identische Intent-Status.**
  Für denselben Zustand gelten dieselbe Bedeutung, dieselbe Bezeichnung je
  Sprache und dieselben Aktionsregeln. Keine plattformspezifischen Status,
  abweichenden Freitext-Auswertungen oder stillen Ersatzinterpretationen.
- Zustandsdefinitionen, Bezeichnungen und Overview-Zuordnungen als gemeinsamen
  Vertrag pflegen und die Parität durch Regressionstests absichern.
  Änderungen müssen Server/API, Desktop-GUI und Android gemeinsam abdecken;
  erforderliche Client-Updates ausdrücklich benennen.
- Nach der Zustandsumstellung eine vollständige Liste aller Zustände mit
  sichtbarer Bezeichnung und Mapping auf die Overview-Spalten liefern.
  Nicht angezeigte Zustände sowie die zweiminütige Anzeige unter „Erledigt“
  ausdrücklich kennzeichnen.

## Datenzugriff und Performance

Diese Regeln gelten für Server, API, Desktop und Hintergrundverarbeitung:

- **Relational speichern.** Fachliche Attribute als normale, passend typisierte
  Tabellenspalten speichern; Beziehungen als relationale Zuordnungen mit
  Schlüsseln und passenden Constraints modellieren. Das gilt insbesondere für
  Listenfelder, Status, Zuordnungen, Zeitstempel sowie Filter- und Sortierfelder.
- **Zielzustand: kein JSON in der Datenbank.** Die Umstellung endet nicht bei
  schneller gelesenen Listenfeldern neben unverändert weitergeschriebenen
  JSON-Datensätzen. Auch die betroffenen Detaildaten, Schreibpfade, Journale
  und Quittungen sind relational umzustellen. JSON nicht ersatzweise in TEXT,
  BYTEA/BLOB, Nebenablagen oder generischen Payload-Spalten verstecken.
  Notwendige Ausnahmen bleiben bis zur ausdrücklichen Nutzerfreigabe gesperrt.
- **Saubere Lese- und Schreibzugriffe.** Parametrisierte `SELECT`, `INSERT`,
  `UPDATE` und `DELETE` auf typisierten Spalten und Beziehungen verwenden.
  Keine JSON-Operatoren, JSON-Zerlegung oder JSON-Zusammenbau in den regulären
  SQL-Pfaden. JSON-Altbestände dürfen ausschließlich für die einmalige,
  verlustfreie Migration ausgelesen werden. API-Antworten erst in der
  Anwendung serialisieren.
- **Keine JSON-Persistenz ohne ausdrückliche Freigabe.** Fachliche Datensätze
  nicht als JSON-/JSONB-Dokumente speichern, auch nicht als serialisiertes JSON
  in einer TEXT-Spalte. Eine technisch notwendige Ausnahme vorher konkret
  benennen und vom Nutzer freigeben lassen. Vorhandene JSON-Persistenz ist keine
  pauschale Freigabe für neue oder ausgeweitete JSON-Speicherung.
- **Keine Rekonstruktion im Leseweg.** Listen-, Filter- und Sortierattribute
  nicht während eines `SELECT` aus gespeicherten JSON-Dokumenten herausparsen.
  Auch generierte JSON-Metadaten oder weitere JSON-Projektionen ersetzen kein
  ordentliches relationales Schema. Normale Spalten direkt in den fachlichen
  Schreibpfaden innerhalb derselben Transaktion pflegen, nicht nachträglich über
  Synchronisierungs-Trigger oder Hintergrundkopien.
- **Bestandsdaten verlustfrei migrieren.** Bestehende JSON-Daten nicht ungefragt
  löschen oder abschneiden. Ihre Inhalte und Beziehungen bei der Schemaumstellung
  vollständig erhalten; verbleibende notwendige JSON-Ausnahmen ausdrücklich
  zur Freigabe vorlegen. JSON als API-Transportformat ist davon zu unterscheiden
  und keine Freigabe zur Speicherung.
- **Nur benötigte Daten laden.** Eine Liste lädt ausschließlich die Felder
  der angeforderten Listenseite. Niemals alle Intents, Aufträge, Sessions,
  Fragen oder Historien laden und anschließend im Server oder Client filtern,
  sortieren, kürzen oder paginieren. Eine paginierte Oberfläche allein ist
  keine Datenbank-Paginierung.
- **Listen sind gezielte `SELECT`s auf bestehenden Tabellen.** Benötigte Spalten
  ausdrücklich auswählen, Filter und Sortierung mit passenden Indizes
  unterstützen und die Ergebnismenge bereits in SQL begrenzen. Nicht
  `SELECT *`, vollständige JSON-Dokumente oder Binärdaten holen, wenn wenige
  Metadaten genügen.
- **Echte Seitengrenzen.** Stabile Sortierung mit eindeutigem Tie-Breaker,
  Cursor-Bedingung und festem `LIMIT` verwenden. Suche und Filter gehören vor
  das `LIMIT` in SQL. Eine Anfrage lädt genau eine Seite; weitere Seiten nur
  bei tatsächlichem Bedarf, nicht automatisch die gesamte Liste.
- **Details erst beim Öffnen.** Nur den ausgewählten Intent bzw. die ausgewählte
  Session laden. Auch deren Ausführungen, Nachrichten und Ereignisse paginieren.
  Prompts, Anhänge, native Toolausgaben, vollständige Ausführungsprofile und
  Ergebnistexte gehören nicht in Listen oder globale Snapshots.
- **Kein globaler Datenstaubsauger.** Der normale Desktop-Snapshot enthält nur
  notwendige globale Zustände, Referenzen und kleine Zähler, keine Historie
  und keine versteckten Detaildaten. Obergrenze: **200.000 Byte unkomprimiertes
  JSON pro normaler Snapshot-/Listenantwort**. Kompression zählt nicht als
  Erfüllung dieser Grenze.
- **Einfach vor clever.** Keine zusätzlichen Lesetabellen, materialisierten
  Views, neuen Datenbank-Views, Synchronisierungs-Trigger oder sonstigen
  parallelen Datenhaltungen als Performance-Fix ohne ausdrückliche Freigabe.
  Zuerst Datenfluss, gezielte `SELECT`s und Indizes korrigieren.
- **Keine N+1-Abfragen und keine historischen Vollscans im Takt.** Benötigte
  Zuordnungen mengenorientiert abfragen. Zähler und Statistiken gezielt in SQL
  aggregieren; dafür keine vollständigen Datensätze zum Client übertragen.
  Nicht große JSON-/TEXT-Inhalte für jedes Filterfeld erneut parsen.
- **Aktualisierungen begrenzen.** Nur betroffene Einträge bzw. die benötigte
  sichtbare Seite aktualisieren, nicht bei jedem Ereignis die gesamte Historie
  neu laden. Caches begrenzen und nach Server, Projekt, Filter und Revision
  trennen; verspätete Antworten dürfen keinen neueren Stand überschreiben.
- **Schreibsperren kurz halten.** Historische Suche, Statistikberechnung und
  umfangreiche Bereinigung nicht unter einer globalen Schreibsperre erledigen.
  Hintergrundarbeit begrenzen und sicher wiederaufnehmbar machen.
- **Originale und Semantik bewahren.** Keine Originaldaten abschneiden oder
  verändern, um eine Größenmessung zu verbessern. Status-, Eigentums- und
  Löschschutzprüfungen dürfen durch einen Performance-Fix nicht entfallen.
- **Nachweisen statt behaupten.** Antwortgröße, wiederholte Antwortzeiten,
  Abfrageanzahl und Indexnutzung prüfen. Größen- und Seitengrenzen durch
  Regressionstests absichern. Eine schnelle Einzelmessung oder ein kleinerer,
  aber weiterhin falscher Snapshot ist kein abgeschlossener Fix.
- **Keine versteckten Rückfälle.** Ein neuer Client darf nicht still auf einen
  alten Vollsnapshot zurückfallen. Erforderliche Server-/Desktop-Updates und
  noch nicht umgestellte Aufrufstellen ausdrücklich benennen.

## Test- und Rollout-Grenzen

- Keine Testdatenbanken starten, sofern der Nutzer dies nicht ausdrücklich
  wieder freigibt. Zustandslose Tests und reine Compile-Prüfungen sind möglich;
  nicht ausgeführte Datenbanktests klar benennen.
- Bei Rollouts keine Datenbanksicherungen anlegen.
- Ungenutzten Docker-Build-Cache bei Rollouts bei Bedarf ohne erneute Rückfrage
  bereinigen, insbesondere bei Platzmangel. Diese Freigabe gilt nicht für
  Datenbanken, Docker-Volumes, laufende Container oder sonstige Nutzerdaten.

## Oberflächen

Diese Designregeln des Nutzers gelten bei UI-Arbeiten in diesem Repository:

- Die OpenCode-Session zeigt den vollständigen nativen Verlauf: Prompts,
  Diskussionen, Fragen samt Antworten und Tool-Ausgaben in Quellreihenfolge.
  Native Texte nicht anhand von Factory-Metadaten ausblenden, umschreiben
  oder nach Zeitstempeln neu sortieren. Unbekannte Inhalte sichtbar als
  Plaintext darstellen, statt sie zu verstecken. Lange Nachrichtentexte
  nicht in separate Textabschnitte zerlegen. Transportseitig weiter gezielt
  paginieren; ältere Seiten beim Zurückscrollen laden, nicht im Hintergrund
  die gesamte Historie einsammeln. Kompakte Live-Snapshots dürfen bereits
  geladene Fragen und Antworten nicht aus dem Verlauf entfernen.
- Belegbare Factory-Prompt-Anteile standardmäßig einklappen. Das gilt auch
  für Diskussionseinleitung, Interviewanweisungen und Workflow-Handoffs.
  Den eigentlichen Nutzerprompt dabei immer offen lassen; fehlende oder
  leere Metadaten sind kein Beleg, dass der gesamte Text ein Factory-Prompt ist.
  Unbekannte bzw. nicht sicher trennbare Inhalte bleiben vollständig sichtbar.
- Textfelder haben einen ausgewogenen, sichtbar angenehmen Innenabstand auf
  allen Seiten. Links und rechts ähnlich viel Platz wie oben und unten; etwas
  weniger als Buttons, aber nicht der knappe Framework-Standard.
- Platzhalter und Beispieltexte in leeren Textfeldern sind grau und kursiv
  (egui: `design::input_hint`). Eingegebene oder vorausgefüllte Werte behalten
  die normale Textdarstellung.
- Listen als Listen darstellen, nicht als unterschiedlich lange Buttons.
  Gleichrangige Items sind gleich breit; zusätzliche Zähler dürfen die Breite
  nicht verändern. Gilt insbesondere für die Sidebar-Navigation.
- Dialogfenster haben einen angenehmen Abstand zum Fensterrand und ausreichenden
  umlaufenden Innenabstand. Oben rechts steht typischerweise ein Schließen-X;
  beim Scrollen bleibt es erreichbar. Schließen verwirft keine Entwürfe.
- Kurze Bestätigungsdialoge (z. B. „Intent löschen“) bleiben in Breite und
  Höhe kompakt: kein Leerraum bis zum Fensterrand, die Buttons stehen direkt
  unter dem Inhalt. Die Fensterhöhe ist nur eine Obergrenze. Erst bei Überlauf
  scrollt der Inhalt; Titel, Schließen-X und Aktionen bleiben sichtbar. Bei
  neuen oder geänderten Dialogen die tatsächliche Größe in einem kleinen und
  einem großen Fenster per UI-Test prüfen.
- Benötigte Icons mit Phosphor einbinden, nicht durch Emoji oder beliebige
  Unicode-Symbole ersetzen. Icon-Aktionen erhalten verständliche Namen/Tooltips.
- Deaktivierte Buttons zeigen im Tooltip den konkreten Grund der Sperre, auch
  wenn die Sperre von einem übergeordneten Bereich ausgeht.
- Fehler aus Serveranfragen, Anmeldungen und anderen fehlgeschlagenen Aktionen
  nie inline in Formularen oder Ansichten anzeigen. Stattdessen einen kurzen,
  verständlichen Toast zeigen. Technische HTTP-Details gehören in die Diagnose.
  Lokale Eingabehinweise dürfen direkt am Feld stehen.
- Verbindungswechsel kurz als Toast melden. Der dauerhafte Offline-Status
  steht im Header und am Serverknoten der Infrastruktur. Ansichten zeigen
  verfügbare Cache-Daten ohne wiederholte Offline-Hinweise.
- Einstellungen mit explizitem Speichern haben einen einheitlichen Button
  „Speichern“, unten rechts außerhalb des scrollbaren Inhalts.
- Einstellungsformulare richten sich nach „Default-Modelle“: Label direkt am
  Eingabefeld, danach ein sichtbarer, einheitlicher Abstand zum nächsten Feld
  (egui: 8 pt zusätzlich über `design::settings_field`). Dialoge wachsen und
  schrumpfen mit den sichtbaren Feldern. Erst bei ausgeschöpfter Fensterhöhe
  scrollt der Inhalt; Kopf und Speichern bleiben erreichbar.

Konkrete egui-Komponenten und Abstände: `crates/factory-gui/AGENTS.md` und
`crates/factory-gui/src/design.rs`. Das vom Nutzer gewünschte Dark Theme behalten.
Zuvor gestoppte Factory-Dienste nicht für Designarbeiten wieder starten.
