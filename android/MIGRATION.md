# Android: Kotlin-/Compose-Migration

## Aktueller Stand

Die zuletzt offenen Implementierungsbereiche sind umgestellt: zentrale
Activity-/Preview-Worker, Werte-/Secrets-Mutationen sowie Log- und Archivexport.
Unter `android/app/src/main` gibt es keine Java-Produktionsdateien und keine
Executor-/Future-basierten Ausführungspfade mehr. Instrumentierungstests
laufen auch auf dem Android-Emulator. Die folgenden älteren Prüfprotokolle
beschreiben jeweils die damals verfügbare Geräteverbindung.
Die zuletzt genannten Inhalte von Drawer, Projekt-/Intent-/Chat-/Agentenlisten,
Overview sowie Release-/Sync-Seiten sind inzwischen ebenfalls Compose.
Gemeinsame Headeraktionen einschließlich Zusatzmenüs, die Phasen-/Statusleiste,
Projekteinstellungen, Projektanlage und die Werte-/Secrets-Tabelle sind Compose.
Intent-Prompt, Metadaten, Recovery-Hinweise und Verlauf sind ebenfalls Compose.
Die ergänzenden Gesprächsaktionen, Rückfragen, Integrator-/Archivdetails,
Runner-Details und Push-Eingaben sind jetzt ebenfalls Compose.
Leseaufträge sind lifecycle-gebundene Coroutines; angenommene Mutationen und
Exporte besitzen davon getrennte Prozess-Lebensdauer. Details im Abschluss unten.
Die Versionen für AGP, Kotlin und Compose Multiplatform stehen in `build.gradle`.
Die Aufteilung zwischen Android-Host und gemeinsamem Modul sowie die
Testbefehle beschreibt [der Android-Leitfaden](../docs/android.md).

Für Compose Multiplatform liegen die Infrastrukturansicht, Runner-Tätigkeiten,
Chatstatus und die Logkonsole in `:shared`. `:app` liest die Android-Snapshots,
stellt lokale Logzeilen und Zeitformate bereit und bindet die gemeinsamen
Ansichten in die Activity ein. Die Instrumentierungstests prüfen unter anderem
das Aktualisieren geöffneter Runner-Details, die Leseposition im Log und die
Trennung der Listenfilter beim Projektwechsel.

Zusätzlich zu `DoubleEscape`, `EdgeNavigation`, `PromptDelivery`, `SentDraft`
und den Verbindungsdetails wurden in der Fortsetzung folgende Bereiche migriert:

- `Api`: Kotlin-Fassade mit getrenntem HTTP-Transport, Seitenzusammenführung,
  Artwork-Cache, direkten API-Ansichten und Antwortvalidierung (siehe `API-VIEWS.md`). Serverrouten,
  Header, Grenzen und Kompatibilitätsregeln bleiben erhalten.
- `Vault`: Kotlin mit identischem Alias und Envelope-Format. Alle Instanzen
  verwenden denselben Klassenmonitor wie die Outbox, auch bei erstmaliger
  Schlüsselerstellung. Es gibt keine Lock-Reihenfolge zwischen Instanz- und
  Klassenmonitoren mehr.
- `Outbox`: typisierte unveränderliche `PendingDelivery`, injizierbare Speicher-
  und Transportgrenzen sowie separate Receipt-Prüfung. Späte Antworten dürfen
  keine neueren Requests entfernen; Wiederholungen verwenden dieselben IDs.
- `EventService`: Kotlin und Service-eigener Coroutine-Scope; Abbruch bei
  Zerstörung und Android-Timeout. Datenzugriff und Benachrichtigungszustand
  sind im Repository getrennt.
- `SnapshotEvents`: Coroutine-basiertes Lesen mit Cursor, begrenztem SSE-Decoder,
  Backoff und vom UI-Thread unabhängigem Verbindungsabbau. Nicht unterstützte
  optionale Event-Routen beenden den Stream ohne Wiederholungsschleife.
- `Updates`, `UpdateProvider` und `YoloApplication`: Kotlin, bestehende
  Update-/Signaturprüfung und gezielte Bereinigung veralteter Push-Daten.
- App- und Benachrichtigungseinstellungen: Compose mit expliziten Aktionen.
  Sie lösen weder selbst Statusabfragen aus noch starten sie Benachrichtigungen
  ohne Nutzeraktion.
- `Section`, `NavigationDestination`, `NavigationSnapshot`: typisierte Ziele
  und eine zu alten Activity-Bundles kompatible Zustandsgrenze. Projekt, Factory,
  Bereich, Filter, Detailziele und Overview-Scrollzustand werden gespeichert.
  Entwurfsfehler verhindern nicht mehr das Speichern der Navigation.
- Chat-Historie: `ConversationHistory`, Archivtransport/-Reader, Reihenfolge und
  Prompt-Metadaten sind Kotlin. Caches und Cursor liegen außerhalb der View-
  Erstellung; unbekannte Toolfelder und Anhangmetadaten bleiben erhalten.
- Rückfragen: `OpenCodeQuestion`, `ConversationQuestions`, Platzierungslogik und
  Tool-Presentation sind Kotlin. Die Rückfrage-Auswahl, Tabs und Antwortübersicht
  sind Compose mit unveränderlichen `QuestionReplyUiState`-Werten aus dem
  `ConversationViewModel`. Auswahl verändert Entwürfe, sendet aber nicht.
- `ConversationReadScope`: serieller Coroutine-Lesebereich je geöffneter
  Konversation, an die Activity-Lebensdauer gebunden und beim Verlassen abbrechbar.
  Der bisherige Chat-Executor und sein `Future` sind entfernt; Versand ist davon
  unabhängig.
- `ConversationViewModel` speichert Scrollanker, Pixeloffset, Follow-Zustand und
  geöffnete Toolblöcke bei Activity-Neuerstellung und über `SavedStateHandle`.
  Die Rückfrage-Tabauswahl wird revisions- und konversationsgebunden gespeichert.
  Antworten, Entwürfe und Zugangsdaten werden dabei nicht im Bundle gespeichert.
  Fehlende ältere Anker werden über die vorhandenen, fortschreitenden Archivcursor
  nachgeladen; ersetzte Streaming-Blöcke bevorzugen denselben Nachrichtenanker.
  Scrollkorrekturen erfolgen nach dem Layout. Intent-/Orchestrator-Ansicht und
  Integrator-Auswahl bleiben ebenfalls im Navigationszustand.
- `DirectAction`, `ChatIntent`, `IntentSessionContext` und `DirectOptions` sind
  Kotlin. Die Java-Text-/Unicode-Validierungsregeln bleiben explizit erhalten.
- `SessionEditor` ist ein Kotlin-Controller ohne Activity-, Netzwerk- oder
  Outbox-Verantwortung. Das Session-Textfeld, die Anhangsvorschau, lokale
  Dateientfernung und die Sende-/Delivery-Aktionen sind Compose. Normale Prompts
  und Rückfrageantworten verwenden dasselbe `TextFieldState`, ohne gegenseitig
  ihre Entwürfe oder Textauswahl zu überschreiben. `ComposerTextState` hält den
  kanonischen Text; semantische Aktionen lesen ihn synchron vor Tab-/Auswahlwechsel,
  Speichern und Senden. Eine nachgelagerte Composition-Beobachtung ist dafür keine
  Voraussetzung. Verspätete Receipts löschen keine neueren Entwürfe.
  Bild-Zwischenablageinhalte werden über `contentReceiver` nur bei reinen
  Bild-URI-Clips konsumiert, gemischte Clips behalten Standard-Text-Paste.
  Die Container für Navigation und die bestehende Live-Statuszeile bleiben noch
  native Hosts. Die große Bildvorschau rendert ebenfalls vollständig in Compose.
- Rich-Text: Markdown, Inline-Formatierung, Web-/Dateilinks, Tabellen, Code,
  Syntaxfarben und nummerierte Diffs werden durch Compose gerendert.
  `TranscriptDocument` und `TranscriptCode` erzeugen die unveränderlichen
  Darstellungsdaten vor der Composition. Unbekanntes HTML und externe Bildsyntax
  bleiben sichtbarer Text; Ressourcen werden nicht automatisch geladen.
  `TranscriptPreview` erhält formatierte Übersichtszeilen ohne Abhängigkeit von
  internen Compose-Views. Der bestehende Nachrichtengruppen-/Tool-/Statushost in
  `OpenCodeTranscript` bleibt noch teilweise Java/Views; diese Teilmigration ersetzt ihn nicht.
- Tool-Inhalte: `ToolCardProjection` und `ToolCardScreen` übernehmen Shell-Ausgaben,
  Eingaben, Patches, File-Read-Markierung, Toolfehler, Kürzungshinweise und archivierte
  Rückfragen einschließlich Optionen/Antworten. Die UI ist Compose. `ToolPreview`
  ist Kotlin und erhält die bisherigen UTF-16-/Zeilenbudgets sowie den expliziten
  Vollausgabe-Link. `TranscriptActivityTurn` macht Turn-Abschluss auch für Compose
  beobachtbar, ohne den erfassten Toolstatus zu verändern.
- Gruppenschalter: `TranscriptDisclosure` hält die bisherigen stabilen
  Activity-/Prompt-/Task-Schlüssel, lazy erstellte Details und das Scroll-Reveal
  beim expliziten Öffnen. Der Schalter selbst ist vollständig Compose, mit
  CLI-Typografie ohne Buttonfläche, Plus/Minus, Tooltips und lebenszyklusgebundener
  Aktivitätsanimation. Abschlusscallbacks stoppen die Animation, ohne erfasste
  Tooldaten zu verändern. Factory-Prompt-Schalter bleiben petrol; Task-Ergebnisse
  behalten ihre Symbole, Farben und farbigen Titelabschnitte. Recomposition
  baut keine Details erneut auf und löst keine Reads aus. Native Detailcontainer
  dienen weiter als Platzierungsgrenze für die noch nicht migrierten Task-Inhalte.
- Factory-Übergabeblöcke: `TranscriptHandoffView` rendert Receipt und gegebenenfalls
  den vollständigen Hinweis in Compose, mit Petrol-Markierung rechts. Die
  Factory-Prompt-Markierung bleibt links. Nach erfolgreicher Übergabe wird der
  bereits erledigte Vorbereitungshinweis wie bisher nicht wiederholt; native
  Toolaufrufe und der separate Block nach der Antwort behalten ihre Positionen.
  Overview-Auszüge bleiben formatiert, mit Petrol und fetter Receipt-Zeile.
- Promptcontainer: `TranscriptPromptView` rendert Nutzertext, Factory-Vorgaben,
  linke Markierung und Hintergrund vollständig in Compose. Die bisherige
  Literal-/Markdown-Entscheidung, Zeilenabstände, selektierbare vollständige
  Inhalte, Expansion-Schlüssel und Block-Tags bleiben erhalten. Geteilte
  `TranscriptRichTextProjection` vermeidet unterschiedliche Markdown-Pfade.
  Overview-Auszüge sind weiterhin formatiert und auf die letzten drei sichtbaren
  Zeilen begrenzt, ohne eine Composition oder Statusabfrage aufzubauen.
- Bereits eingereichte Prompts: `SubmittedPromptContent` ist ein unveränderlicher
  Snapshot von Bild-/Dateianhängen und Zustellaktionen. Vorschau, Dateinamen,
  Fehler und Zustellaktionen sind Compose; die native Anhangs-Callback-Fabrik
  wurde entfernt. Bilder sind hier nur lesbar, Dateien erhalten keine Löschaktion.
  Pending-/Operation-ID-Regeln und Sperrgründe bleiben wirksam. Erst eine explizite
  aktivierte Aktion ruft den bisherigen POST-/Request-ID-Pfad des Aufrufers auf;
  Recomposition, Expansion und Vorschau erzeugen keine Zustellungs-Writes.
- Übrige Text-/Statusblöcke: `TranscriptPanelView` rendert Verdichtungen,
  archivierte Fragen samt beantwortet-Badge, Review-Ergebnisse, Denkstatus und
  vollständige literale Fallbacks in Compose. `TranscriptCompaction` erhält
  Status-/Grund-Erkennung und die bisherigen Java-Whitespace-Regeln.
  Unbekannte Verdichtungs-/Retry-/Turn-Formate bleiben vollständiger Plaintext.
  Review-Erkennung verwendet weiterhin denselben strikten Android-JSON-Reader;
  unbekannte Felder und doppelte JSON-Schlüssel werden nicht als Entscheidung
  normalisiert. Parser und Schemaentscheidung sind jetzt Kotlin
  (`TranscriptReviewDecision`, `TranscriptJson`), mit direkt testbarer Schemafunktion.
- Native Transcript-Projektionen: `TranscriptNativeProjection` übernimmt
  Turn-/Ausführungsabschluss, native Parts-Priorität, die verlustfreie Erkennung
  leerer Assistant-Schritte und die Plaintext-Extraktion. `TranscriptToolHeading`
  erhält Shell-Aliasse, Argumentpriorität, Streaming-Fallbacks und Statuslabels.
  `TranscriptDiagnostics` rendert vollständige sortierte Felder einschließlich
  separat dekodierter JSON-Response-Bodies; kein Größenbudget versteckt Diagnostik.
  Alle Projektionen arbeiten ausschließlich auf vorhandenen Daten.
- Transcript-Host: `OpenCodeTranscript` ist vollständig Kotlin. Konstruktor-
  und Methodenüberladungen sowie die verschachtelten Activity-/ToolKey-/
  ToolHeading-/PreviewLine-Datentypen behalten ihre Java-kompatiblen Aufrufe.
  Gruppierung, Turn-Ende, Reihenfolge von Fehlern/Antworten/Übergaben,
  Block-Tags und der einmalige Callback nach dem Einfügen eines blauen Prompts
  bleiben erhalten. `TranscriptPreviewCollector` sammelt die letzten drei
  sichtbaren formatierten Zeilen aus den vorhandenen Views und liefert weiterhin
  eine unveränderliche Liste. Tool-Dialoge verwenden stabile Call-IDs auch nach
  verschobenen Part-Indizes. Die statische native Mono-Textfabrik bleibt nur
  für die noch nicht migrierten Activity-Logansichten erhalten.
- Gemeinsame Bild-Thumbnails: `ImageAttachments` ist Kotlin;
  `ImageThumbnailView` rendert Platzhalter, Fit-Center-Bild, Tooltip und benannte
  Vorschauaktion vollständig in Compose. Der Byte-Loader startet einmal beim
  ersten Anhängen des Hosts, außerhalb der Composition. Ergebnisse überleben
  vorübergehendes Entfernen/Wiedereinhängen, statt beim alten
  `isAttachedToWindow`-Check verworfen zu werden. Recomposition und erneutes
  Anhängen lösen keine weiteren Byte-Lese-/Downloadversuche aus; auch nach
  einem Lesefehler bleibt die explizite Vorschauaktion verfügbar.
  `ThumbnailDecoder` teilt die 8192-Pixel-Grenze und bisherige Zweierpotenz-
  Samplingregel mit Composer-Thumbnails. Inline- und Archiv-Bytegrenzen sowie
  Download-/Dateilöschregeln bleiben in ihren bisherigen Aufrufern erhalten.
  Native Streifen-/Scrollcontainer bleiben vorerst reine Platzierungsgrenzen.
- Folgeaktionen: `TranscriptActionView` ist ein Compose-Link mit synchroner
  Einmal-Beanspruchung vor dem Callback. Wiederholte bzw. bereits zugestellte
  Klickereignisse können dadurch keinen zweiten Folgeauftrag starten.
  Ohne verfügbaren Callback wird weiterhin nur die ausgeführte Aktion angezeigt.
  Keine automatische Intent-/Release-Erstellung durch Rendering oder Recomposition.
  Formatierte Overview-Auszüge und Frage-/Nachrichtenanker bleiben erhalten.
- Antwort-Footer und Turn-Abschlüsse: `TranscriptFooterProjection` erhält die
  bisherige Modell-/Dauer-/Tokenrate-Projektion und die verlustfreie Erkennung
  nativer Abschlussmarker. `TranscriptFooterView` rendert selektierbaren Text,
  Inline-Symbole, Tooltips und Veröffentlichungsangaben vollständig in Compose.
  Veröffentlichungen aktualisieren weiterhin denselben Footer; ein neuer
  Nutzerturn erhält einen eigenen Abschluss. Unbekannte Marker bleiben Rohtext.
  Die Reihenfolge von Text, Symbol und späteren Veröffentlichungen bleibt erhalten;
  native Overview-Auszüge erhalten weiterhin formatierte Symbole ohne zusätzliche
  Composition oder Statusabfrage.
- Live-Status: `ConversationActivityView` rendert Status, Modell-/Runnerdetails und
  die ursprüngliche achtteilige OpenCode-Welle in Compose. Die Arbeitsentscheidung
  ist in Kotlin (`OpenCodeWorkingDots`) und verwendet nur den vorhandenen Snapshot.
  Animationen laufen lebenszyklusgebunden; es entstehen keine Statusrequests.
- Fehler und Retries: `TranscriptNoticeProjection` erkennt dieselben nativen
  Status-/Interruption-Formate. Darstellung, Detailschalter und vollständiger
  technischer Dialog sind Compose. Unbekannte Retry-Formate bleiben sichtbarer
  Rohtext; die komplette Diagnostik einschließlich JSON-Response-Bodies bleibt
  explizit erreichbar. Expansionen behalten ihre bisherigen Schlüssel.
- Schemaformulare: `FormEditor` ist eine Kotlin-/Compose-Grenze zu `FormModel`.
  Bedingungen, typisierte Antworten, rohe numerische Entwürfe, Pflichtfelder,
  Unicode-Codepunktlängen, Werte-/Auswahlgrenzen, Vorschläge und Mehrfachauswahl
  liegen unabhängig von Widgets im Modell. Verborgene oder zeitweise deaktivierte
  Felder verlieren ihren Entwurf nicht. Auswahl und Textänderungen führen
  ausschließlich lokale Modelländerungen aus; der bisherige explizite Versand-
  und verschlüsselte Entwurfspfad des Aufrufers bleibt unverändert.
- Separater Intent-Editor: `IntentComposer` rendert Prompt, Bild-/Dateianhänge,
  erweiterte Optionen und Einreichmodi in Compose. Enter bleibt hier ein
  Zeilenumbruch; nur die explizite Einreichaktion versendet. `IntentSubmitMode`
  erhält die bisherigen Preference-Namen sowie Draft-/Next-Semantik; ein
  eingereihter Intent verwendet weiterhin ausschließlich „Speichern“.
  Entwurfsschlüssel, JSON-Submission und Outbox-Aufrufe bleiben unverändert.
  Das nicht mehr verwendete `ImagePasteEditText` und die native Prompt-Feldfabrik
  wurden entfernt. Nachgelagerte Auswahl-/Bestätigungsdialoge sind noch zu migrieren.
- Große Bildvorschau: `ImagePreviewDialog` ist nur noch die Fenstergrenze;
  Titel, Fortschritt, Bild mit Fit-Skalierung und explizite Schließen-/Löschaktionen
  sind Compose. Archivbilder erhalten weiterhin keine Löschaktion. Hintergrund-
  Laden, Größenlimits, Generationenschutz und Refresh nach Schließen bleiben
  beim bisherigen Activity-Aufrufer; Recomposition löst keine Reads aus.
- Weitere Zustandsmodelle sind Kotlin: `NavigationLoad`, `FactoryRoute`,
  `ModelLabels`, `ModelCatalog`, `OverviewDismissals`, `OverviewPreviewCache`,
  `IntentAction`, `IntentRecovery`, `ProjectSyncCache`, `ProjectUsage` und
  `ReleaseFailureNotices`. Java-Aufrufer behalten ihre bisherigen Methoden,
  Datensatz-Zugriffe und Transportwerte. Cache-Antworten werden weiterhin anhand
  der konkreten laufenden Anfrage verworfen, nicht anhand struktureller Gleichheit.
- Chat-Startauswahl: Runner, Modell und MCP-Aktion sind Compose mit expliziten
  Auswahlereignissen. Die Auswahl wird nicht mehr aus Spinnern ausgelesen.
  Factory bleibt ein fest angezeigter Runner. Die UI löst keine Reads oder Writes aus.
- Auswahl-Dialoge: `ChoicePickerDialog` und `McpPickerDialog` rendern Modell-,
  Runner- und MCP-Auswahl für Intent-/Session-Einstellungen vollständig in Compose.
  Intent-Modell und Runner übernehmen wie bisher beim Antippen; Session-Modelle
  und MCP-Auswahl erst mit „Speichern“. Abbrechen, Zurück und Schließen erzeugen
  keinen Commit. Dialoglokale Modelle halten die Auswahl, nicht Spinner/Checkboxen;
  ein Commit wird vor dem Callback einmalig beansprucht.
  Erforderliche MCPs bleiben sichtbar ausgewählt, deaktiviert und werden nicht als
  optionale IDs gesendet. Frische Kataloge entfernen entzogene IDs; neue Defaults
  werden nur für den bisherigen Intent-Defaultfall ergänzt.
  Eine gespeicherte Serverauswahl geht nicht mehr verloren, wenn der unabhängige
  optionale Katalog beim Öffnen noch fehlt. Der Save-Pfad verwendet die kanonische
  Dialogauswahl, statt sie erneut gegen eine noch leere äußere Liste zu filtern.
  Ohne Katalogbestätigung wird keine leere Freigabeliste behauptet.
  MCP-Dialoge laden keinen unbenötigten Modell-/Providerkatalog mehr.
  Katalogbeobachtung bleibt separat im Lifecycle; Rendering/Recomposition startet
  keine Reads und fehlende MCPs blockieren weder Versand noch Session-Fortsetzung.
  Auswahl-IDs, Draft-Schlüssel und PUT-/Request-ID-Formate der Aufrufer bleiben erhalten.
- Weitere Dialoge sind Kotlin/Compose: Datei-Vorschau, vollständige Toolausgabe,
  native Skriptlogs, Validierungs-/Release-Logs, Bestätigungen, Projektlöschung,
  Agenten-/Session-/Subagentenauswahl, Logexport und Projektwerte/Secrets.
  Es gibt keine Produktionsdialoge auf Basis von `android.app.AlertDialog` mehr.
  `OutputDialogWindow` kapselt nur Fenstermaße und native Scroll-/Platzierung:
  Vollausgabe bleibt ungekürzt, Tool-Identitäten bleiben stabil, Scrollposition
  und bisherige Tail-Follow-Regeln werden nach dem Layout wiederhergestellt.
  Datei-Vorschau startet einmalig per explizitem POST; Schließen unterbricht
  ihren Task. Validierungsreads bleiben im Controller gedrosselt; Release-Reads
  bleiben explizit beziehungsweise Teil des vorhandenen Verbindungsmonitors.
  Recomposition startet keine Abfragen. Bestätigungen beanspruchen Aktionen vor
  dem Callback einmalig; Subagentenabbruch erhält seinen Rückkehrcallback.
  Projektnamen müssen für die Löschung exakt übereinstimmen.
- Projektwerte/Secrets verwenden volatile Dialogzustände statt nativer Felder.
  Bestehende Secrets werden nie vorbefüllt; nur explizites Ersetzen sendet einen
  neuen Wert. Das Abschalten des Ersetzens leert den Eingabepuffer. Android-Autofill,
  View-State-Speicherung und personalisiertes IME-Lernen sind für Secret-Eingaben
  deaktiviert. Mutationen gehen direkt an die bestehende API, nicht über
  Vault/Outbox; Secretfelder werden anschließend aus dem Requestobjekt entfernt.
  Bei unterbrochener Übertragung wird keine Wiederholung angeboten, sondern
  ausschließlich das erneute Laden der Liste. Grant-Aliase erhalten ihre exakten
  gespeicherten IDs bis zu einer expliziten Auswahländerung.
- `ActivityContainer` übernimmt den nativen Activity-Layoutcontainer in Kotlin:
  960-dp-Breite, Header-/Inhaltsplatzierung, ConversationViewport und einmalige
  Systemleisten-/Cutout-/IME-Insets. `HeaderNavigation` erhält die Overflow-Reihenfolge.
  `OverflowMenu` verwendet Compose für Aktionen, Toggle, Auswahl, Untermenüs und
  deaktivierte Hilfetexte; das PopupWindow bleibt ausschließlich die Ankergrenze
  und schließt beim Entfernen des Ankers. Die Zustands-/Lifecycle- und
  Feature-Orchestrierung der `MainActivity` wurde anschließend ebenfalls nach
  Kotlin portiert (siehe Abschluss dieses Schritts unten).
- Weitere echte Zuständigkeiten der `MainActivity` sind in Kotlin extrahiert:
  `ActivityRestoration` hält ausstehende Navigationswiederherstellung; Editor und
  Session-Pane/Integrator werden einmalig übernommen und bei Factorywechsel
  verworfen. `IntentDraftState` erhält die bisherigen Draft-Schlüssel und JSON-
  Felder einschließlich expliziter Null-Auswahl, unbekannter Anhangmetadaten und
  Edit-Token. `ActivityDraftCheckpoint` erhält die Reihenfolge der Lifecycle-
  Schreibvorgänge; ein fehlgeschlagener Draft verhindert nicht das Merken des
  Viewports oder das anschließende Speichern der Navigation.
- `ActivityDocuments` besitzt die Activity-Result-Registrierung, einmalige
  Auswahlcallbacks und den flüchtigen, über Rotation erhaltenen Logexport.
  Ein entfernter Session-/Frageeditor erhält kein verspätetes Ergebnis.
  `DocumentAttachments` übernimmt explizites Einlesen und die unveränderten
  Bildtypen-/Anzahl-/Gesamtgrößengrenzen. Kein Picker und kein Dateiread werden
  durch Erstellung oder Recomposition einer Ansicht gestartet.
- `ActivityBackNavigation` erhält die Back-Priorität des Drawers vor dem
  Detailziel. `ActivityTouchNavigation` sendet beim erfolgreichen Randwischen
  genau ein CANCEL an die untergeordnete Eingabe und konsumiert den Rest der
  Geste; gesperrte, vertikale und Mehrfingergesten öffnen keine Navigation.
- `ActivitySnapshotRefresh` übernimmt Event-Stream-Lifecycle, Revisions-/Boot-
  Wechsel, Dirty-Coalescing, Refresh-Drosselung und Schutz vor späten Callbacks.
  Offlinezustände warten ohne Wiederholungsschleife auf den vorhandenen
  Verbindungsmonitor; Editoren/Animationen verschieben einen Refresh, ohne
  Änderungen zu verwerfen. Ein Livechat verwendet weiterhin seinen vorhandenen
  Snapshot-Pfad. Keine neue Statusabfrage gehört zum Rendern einer Ansicht.
- `ActivityHeader` besitzt Headeraufbau, Aktionsreihenfolge und Projektidentität
  in Kotlin. Headeraktionen und die bestehenden dynamischen Titel-/Statushosts
  bleiben native Platzierungsgrenzen. `PageLoadingOverlay` ist Kotlin;
  Fortschrittsanzeige und `ContentSkeleton` sind Compose. Die neutrale Geometrie
  liegt in der reinen `SkeletonGeometry`-Projektion; Header-/Card-Abstände,
  Phone-Stacking und breite Overview-/Infrastrukturspalten bleiben erhalten.
  Native Layouttests betten Compose jetzt in einen echten Activity-Owner ein,
  statt einen abgetrennten Compose-Host ohne Lifecycle zu vermessen.
- MCP-Auswahl: Der Start eines Chats lädt keinen MCP-Katalog mehr mit. Eine
  unabhängige Lifecycle-Coroutine beobachtet ihn außerhalb der Versand-Queue.
  Nicht unterstützte oder fehlgeschlagene optionale Reads beenden die Beobachtung
  ohne Wiederholungsschleife. Stabile Auswahl-IDs und Projekt-Zugriffsrechte bleiben
  erhalten.
  Auch Intent-/Prompt-Versand und das Speichern von Session-Einstellungen führen
  keine vorgeschaltete MCP-Katalogabfrage mehr aus; die vorhandenen Factory-Writes
  bleiben für Zugriffsprüfung und Receipts maßgeblich.

Die noch vorhandenen Java-Aufrufer und Java-Tests bleiben während dieser
Übergangsphase interoperabel.

Die Verbindungsdetails bestehen jetzt aus:

- `ConnectionUiState`: unveränderliche Darstellungsdaten;
- `ConnectionRepository`: gecachter `StateFlow`, Schutz vor verspäteten
  Antworten anderer Sitzungen und vom Rendering unabhängige Aktualisierung;
- `LegacyConnectionDetailsSource`: Grenze zu bestehendem API-JSON und `Vault`;
- `ConnectionViewModel`: Activity-übergreifender Zustand bei Neuerstellung,
  Coroutine-Abbruch und Zusammenfassung paralleler Hintergrundaktualisierungen;
- `ConnectionDetailsScreen` / `YoloTheme`: Compose und Material 3 mit der
  bestehenden Palette;
- `ConnectionDetailsView`: vorübergehende Einbettung in die native Navigation,
  deren Composition beim Entfernen der Ansicht freigegeben wird.

Der bestehende Hintergrund-Verbindungsmonitor stößt lokale Detailaktualisierungen
an, unabhängig davon, ob die Ansicht geöffnet ist. Zugriffsrollen werden höchstens
einmal pro Minute abgefragt. Ansichtseinstieg, Flow-Abonnements und Recomposition
lösen weder Netzwerkabfragen noch Entschlüsselung aus. Ein anderer API-Client
(auch bei derselben Serveradresse) verwirft die alten Zugriffsdetails.
Der im Repository verwendete API-Client enthält keinen Activity-Logcallback.

Keystore-Alias, Preferences-Namen, Verschlüsselung, Entwurfschlüssel, Outbox-Format
und Serverprotokolle sind unverändert. Die übergeordnete Versandsteuerung in
`MainActivity` und die persistente Outbox sind nun Kotlin. Die bisherigen
Request-/Receipt-, Retry-, Callback- und Draft-Verträge bleiben erhalten.
Edge-to-edge ist explizit aktiviert; der Host wendet Systemleisten-, Cutout- und
IME-Insets einmalig an, nicht erneut innerhalb der eingebetteten Compose-Ansichten.

## Regressionstests und verbleibende Schritte

| Bereich | Bestehende Grundlage | Ergänzung dieses Schritts |
| --- | --- | --- |
| Anmeldung | `AppFlowTest`, `ContractTest` | `MigrationProtocolRegressionTest`: Wiederholungen und abgelehnte Anmeldung |
| Projekte | `ProjectEngineerTest`, `ProjectSyncTest`, `ProjectAutomationTest`, `DesktopParityTest` | bestehende Java-Tests bleiben aktiv |
| Chats und Intents | `ChatIntentTest`, `IntentFlowTest`, `OpenCodeTranscriptTest`, Android-OpenCode-Tests | Versand- und Tastaturtests in Kotlin |
| Anhänge und Entwürfe | `SentDraftTest`, `SubmittedDraftTest`, `OpenCodeAttachmentTest` | Änderungen während Versand, Attachment-Erhaltung |
| Wiederverbindung | `NavigationLoadTest`, `OpenCodeRetryTest` | `SnapshotEventsTest`, `SnapshotEventDecoderTest`, Sitzungswechsel und Coroutine-Abbruch |
| Zustellung | `PromptDeliveryTest`, `SubmittedDraftTest` | `OutboxRepositoryTest`: Prozessneustart, IDs, falsche Receipts, späte Antworten, Schreibfehler und Draft-Wiederherstellung |
| Updates | `ContractTest`, `AppFlowTest` | Checksum-Vertrag und `AppReleaseTest`: stabile, vollständige, eindeutige Release-Assets |
| Compose | bestehender Java-Akzeptanztest verwendet Compose-Semantik für migrierte Texte | `ConnectionDetailsComposeTest`, `AppSettingsComposeTest` |
| Lokale Daten | Format des bisherigen Java-`Vault` | `VaultCompatibilityTest`: altes Envelope-Format, bestehender Alias, mehrere Vault-Instanzen |
| Navigation | bisherige Activity-Bundle-Schlüssel | `NavigationSnapshotTest`, `NavigationBundleTest`: Roundtrip, alte Bereiche, exklusive Detailziele, Framework-State |
| Foreground-Service | vorhandener optionaler `dataSync`-Service | `AgentNotificationRepositoryTest`: aktuelle Zählung, widerrufene Anmeldung, fehlende Credentials, Abbruch ohne Änderung von Entwürfen/Outbox |
| Chat-Archiv | bestehende Java-Tests bleiben Interop-Regressionen | `ConversationArchiveReaderTest`: Cache, ältere Seiten, Cursorfehler, alte Server und vollständige native Felder über einen lokalen HTTP-Teststub |
| Chat-Zustand | bestehende Entwurfsschlüssel bleiben unverändert | `ConversationViewModelTest`, `ChatViewportRestoreTest`: Prozesszustand, Quellenwechsel, Streaming-Anker und keine Antworttexte im SavedState |
| Chat-Coroutines | keine gemeinsame Queue mit Versand | `ConversationReadScopeTest`: Abbruch vor Dispatch, Activity-Abbruch und Unterbrechung laufender Reads |
| Rückfrage-Compose | bestehende Prompt-/Anhangbearbeitung bleibt separat | `QuestionReplyComposeTest`: vollständiger Text, Auswahl, Read-only-Zustand und keine automatischen Aktionen |
| Optionale MCPs | bestehende Serverrouten und Auswahl-IDs | `OptionalMcpPollingTest`: kein Katalog-Read zum Chatstart, fehlende Route, Abbruch und keine Fehlerschleife |
| Promptzustand | bisheriger verschlüsselter Entwurfspfad bleibt unverändert | `PromptDraftStateTest`: Prompt-/Antworttrennung, Textauswahl und verspätete Receipts |
| Rich-Text | vorhandene Archiv-, Tool- und Statusverträge bleiben aktiv | `TranscriptDocumentTest`, `TranscriptCodeTest`: verlustfreie Texte, sichere Links, Streaming-Fences, Tabellen und Syntax-/Diff-Projektion |
| Rich-Text-Compose | TextView-interne Rich-Text-Tests wurden auf die neue Oberfläche übertragen | `TranscriptRichTextComposeTest`, `TranscriptIntegrationComposeTest`: explizite Linkaktionen, echte Renderer-Einbettung, Prompt-/Summary-Darstellung, Umbruch, Factory-Disclosure und Orchestrator-JSON |
| Chat-Startauswahl | stabile Runner-/Modell-IDs und vorhandene Versandfunktion | `ChatStartOptionsComposeTest`: schmale Ansicht, große Schrift, feste Factory-Auswahl und ausschließlich explizite Aktionen |
| Session-Editor | bestehende Entwurfsschlüssel, Request-IDs und Outbox-Aufrufe | `ComposerPolicyTest`, `ComposerTextStateTest`, `ComposerComposeTest`: Enter/Shift/Ctrl, gemischte Zwischenablage, synchroner letzter Edit, Receipt-/Auswahlzustand und explizite Aktionen |
| Tool-Inhalte | vorhandene Archivdaten, Gruppierung und Popup-Auswahl | `ToolCardProjectionTest`, `ToolCardComposeTest`, bestehende `ToolPreviewTest`: vollständiger Text, Typen/Fallbacks, Patch-Deduplizierung, Budget, Turn-Abschluss und Vollausgabeaktion |
| Live-Status | bisherige Warte-/Antwort-/Zustelllogik und Wave-Timing | `OpenCodeWorkingDotsTest`, `ConversationActivityComposeTest`: revisionsgebundene Antwortzustellung, lokale Arbeitsentscheidung, Geometrie, Statusfarben und Sichtbarkeit |
| Fehler/Retry | native Fehlermeldung und vollständige Diagnostik | `TranscriptNoticeProjectionTest`, `TranscriptNoticeComposeTest`: genaue Interruptionserkennung, ungültige Retrydaten, vollständige Details und expliziter Dialog |
| Schemaformulare | vorhandene Form-/Draft-Protokolle | `FormModelTest`, `FormComposeTest`: numerische Typen/Rohentwürfe, Bedingungen, Erhaltung verborgener Werte, Mehrfachauswahl, Grenzen und explizite lokale Änderungen |
| Intent-Editor | Preference-Namen und bestehende Submission-/Outbox-Semantik | `IntentSubmitModeTest`, `IntentComposerComposeTest`, `ComposerClipboardComposeTest`: Einreichmodi, kein Versand per Enter/Recomposition, explizite Vorschau-Löschung und Clipboard-Routing |
| Große Bildvorschau | bisheriger Hintergrundloader, Größenlimits und Archiv-/Entwurfsunterscheidung | `ImagePreviewComposeTest`: Ladezustand, explizite Aktionen, echte Dialog-Composition mit Lifecycle-/Saved-State-Ownern und Schließen vor Anhangslöschung |
| Weitere Zustandsmodelle | bestehende Java-Interop-Tests bleiben aktiv | `FactoryRouteTest`, `ModelLabelsCompatibilityTest`, `ProjectSyncCacheIdentityTest`: Adressgrenzen, Java-Unicode-Regeln und Identität laufender Anfragen |
| Antwort-Footer und Turn-Abschlüsse | gemeinsame Desktop-/Android-Markerfixtures und bestehende Transcript-Tests | `TranscriptFooterTest`, `TranscriptFooterComposeTest`, angepasste Desktop-Parität/Integration: Dauer/Tokenrate, verlustfreier Fallback, Status-/Veröffentlichungsreihenfolge, neuer Turn, formatierte Overview-Auszüge und Umbruch bei großer Schrift |
| Transcript-Gruppen und Factory-Übergabe | bisherige Expansion-/Scrollschlüssel und angepasste Paritäts-/Anhangstests | `TranscriptDisclosureTest`, `TranscriptDisclosureComposeTest`, `TranscriptHandoffComposeTest`: lazy Inhalte, explizite Expansion, Recomposition, Turn-Ende, Titel-/Previewfarben, Bildausrichtung und rechte Petrol-Markierung |
| Promptcontainer und eingereichte Anhänge | vorhandene Prompt-/Delivery-Verträge und angepasste Marker-/Scrolltests | `TranscriptPromptUiTest`, `TranscriptPromptComposeTest`: Unicode/Spacing, gemeinsame Markdown-Projektion, unveränderliche Snapshots, Bild-only-Prompt, linke Markierung, Expansion/Anker und ausschließlich explizite erlaubte Zustellaktionen |
| Verdichtung, Review, archivierte Fragen und Folgeaktionen | bestehende strikte Review-Erkennung und DirectAction-Verträge | `TranscriptPanelTest`, `TranscriptPanelComposeTest`, angepasste Integration/Parität: vollständige Fallbacks, Whitespace, Review-Deduplizierung, Badge-/Antwortreihenfolge und Einmal-Beanspruchung vor dem Aktionscallback |
| Kotlin-Transcript-Projektionen | bestehende Java-Interop-/Tool-/Desktop-Marker-Tests bleiben aktiv | `TranscriptReviewDecisionTest`, `TranscriptNativeProjectionTest`, `TranscriptDiagnosticsTest`, `TranscriptJsonContractTest`: Schema, nullable Felder, unbekannte Erweiterungen, Unicode-Regeln, Typ-/Parts-Priorität, Diagnostik sowie echter Android-Reader mit Duplikaten und vollständigem Dokumentverbrauch |
| Kotlin-Transcript-Host | bestehende Java-Aufrufer und Compose-Integrations-/Scrolltests | `TranscriptToolKeyTest`: verschobene Parts, stabile Call-IDs, falsche Part-Typen, Index-only-Auswahl, native/synthetische Shell-Ergebnisse und unveränderte Snapshot-Referenzen |
| Gemeinsame Bild-Thumbnails | bestehende Archiv-/Prompt- und Vorschauaktionen | `ThumbnailSamplingTest`, `ImageThumbnailComposeTest`, angepasste Anhangs-/AppFlow-Tests: Dimensions-/Samplinggrenzen, einmaliger Loader, Ergebnis während Detachment, Recomposition, benannter Fehlerfallback und Fit-Center-Geometrie |
| Modell-/MCP-/Runner-Dialoge | bestehende Intent-/Session-Write-Protokolle und optionale MCP-Beobachtung | `OptionPickerModelTest`, `OptionPickerComposeTest`, erweiterte `test_optional_mcp_boundaries.py`: lokale Auswahl/Abbruch, expliziter Einmal-Commit, Katalogreconciliation, erforderliche/entzogene IDs und Erhaltung gespeicherter Auswahl ohne vorgeschaltete Katalogabhängigkeit |
| Ausgabe-/Bestätigungsdialoge und Container | bestehende Source-/Call-IDs, API-Routen und Follow-Regeln | `OutputDialogPolicyTest`, `OutputDialogComposeTest`, `OverflowMenuComposeTest`, angepasster `AppFlowTest`: Bounds, Throttling, unveränderte Text-/Metadatenprojektion, Abbruch, Einmal-Ausführung, exakte Projektbestätigung, Headerreihenfolge und Popup-Detachment |
| Projektwerte/Secrets | bestehende direkte API-Mutationen und Grant-Aliase | `ProjectValueEditorTest`, `ProjectValueDialogComposeTest`: kein Secret-Prefill, explizites Ersetzen, exakte Grant-IDs und Payloads, Validierung, kein Request vor Bestätigung und Abbrechen ohne Mutation |
| MainActivity-Kernzustand und Dokumente | bestehende Bundle-, Draft- und Activity-Result-Verträge | `ActivityRestorationTest`, `IntentDraftStateTest`, `ActivityDraftCheckpointTest`, `ActivityDocumentsTest`: einmalige Wiederherstellung, exakte Schlüssel/Payloads, Fehlerreihenfolge, Ergebnis-Cancellation und Editorwechsel |
| Native Layout-/Eingabegrenzen | bestehende Header-, Overlay- und Viewport-Verträge | `ActivityLayoutPolicyTest`, `ActivityInteractionTest`, `ContentSkeletonComposeTest`, angepasste `PageLoadingOverlayTest`/`ConversationViewportTest`: Aktionsregeln, Geometrie, echte Lifecycle-Owner, Back-Priorität und Child-CANCEL |
| Event-Reconciliation der Activity | bestehender unabhängiger Snapshot-Stream und Verbindungsmonitor | `ActivitySnapshotRefreshTest`: kein I/O bei Projektion, Burst-Coalescing, Livechatpfad, Dirty-Erhaltung, keine parallelen Reads, Stop/verspätete Callbacks, Serverneustart und Cursor-Rewind |
| Kotlin-Activity und Feature-Aufteilung | bestehende JVM-/Android-Akzeptanztests und unveränderte API-/Outbox-Protokolle | `MainActivityMigrationTest`, `test_main_activity_migration.py`, angepasste MCP-Source-Checks und `AppFlowTest`: echte ComponentActivity, Java-kompatible statische APIs, Instanzmonitor der API-Verwaltung und Kotlin-Versand-/Historienimplementierung |
| Einmalige MCP-Lifecycle-Installation | optionale Kataloge bleiben unabhängig von Versand und UI-Aufbau | `McpObservationRegistryTest`: stabile Observer-Anzahl, Pause/Resume nur aktiver Views und kein erneuter Read nach normalem Abschluss oder Fehler |
| Restliche Tool-/Statusansichten | bestehende Phasen-, Infrastruktur-, Provider- und Logverträge | Kotlin-Ports von `OpenCodeRowActivity`, `PhaseSelectorView`, `ConnectionHeaderView`, `InfrastructureView`, `ProviderUsageView`, `ComponentLogView` und `ComponentLog`; bestehende Java-Tests bleiben kompatibel |
| Dokument-/Archivanhänge | bestehende Größen-, Format-, Integritäts- und Draft-Verträge | `PromptFilesTest`, `PromptFilesIntakeTest`, `MigratedViewsTest`: UTF-8-Namenlimit, MIME-Auswahl, gemeinsames Bytebudget, unveränderte Payloads, Ablehnung ohne Draft-Änderung und getrennte Kopier-/Aktivitätsanzeige |

### MainActivity: Kotlin-Port abgeschlossen

`MainActivity.java` ist entfernt. `MainActivity.kt` erbt direkt von
`ComponentActivity` und besitzt den tatsächlichen Lifecycle und Activity-Zustand;
es gibt keinen Java-Activity-Unterbau. Der geprüfte Stand umfasst 48 Kotlin-Dateien
für die Activity und ihre ausgelagerten Features; die Activity selbst bleibt mit
753 Codezeilen unter der unveränderten 800-Zeilen-Grenze.

Die Feature-Extensions (`ActivityConnection`, `ActivitySync`, `ActivityComposer`,
`ActivityDeliveryTransport`, Projekt-/Intent-/Agenten-/Release-/Archivbereiche)
enthalten die tatsächlichen bisherigen Abläufe, keine Aufrufe einer Legacy-Activity.
`ActivityConversation` besitzt den Konversationszustand; Lifecycle, Historie,
Projektion, Rückfragen, Controls und Transcript liegen in getrennten Kotlin-Dateien.
Integrator-Timeline und Automationszeilen sind eigenständige Kotlin-Komponenten.
Innere Callback-Receiver und frühzeitige Lambda-Rücksprünge bleiben explizit;
API-Zugriff synchronisiert weiterhin auf der Activity-Instanz.
Die fünf von Java aufgerufenen statischen APIs bleiben über `@JvmStatic` erhalten.
Der Port ändert weder Factory-Routen noch persistente Request-IDs, Draft-Schlüssel
oder die Zustell-/Retry-Orchestrierung.

Der Kotlin-Lifecycle-Check hat eine bisher verdeckte Mehrfachregistrierung der
optionalen MCP-Beobachtung sichtbar gemacht. `McpObservation.install` installiert
jetzt einmalig in `onCreate` einen Lifecycle-Owner. Views registrieren nur ihre
flüchtigen Beobachtungsaufträge. STOP pausiert aktive Aufträge; abgeschlossene,
geschlossene, fehlgeschlagene oder nicht unterstützte Kataloge werden entfernt
und nach Resume nicht erneut gestartet. Ohne View-Auftrag erfolgt kein Read.
Es wurden keine Lint-Regeln unterdrückt und keine optionalen Tools zu
Ausführungsvoraussetzungen gemacht.

Die Umstellung wurde isoliert gegen den vorhandenen Projektstand kompiliert und
geprüft, bevor die neuen Quellen übernommen wurden. Die Übernahme prüfte den
unveränderten Java-Eingabestand und überschrieb keine vorhandenen Kotlin-Dateien.

### Tool-/Statusansichten und Prompt-/Anhangseditor: Kotlin-Port abgeschlossen

Die zehn verbliebenen Java-Implementierungen dieses Schritts sind entfernt:
`OpenCodeRowActivity`, `PhaseSelectorView`, `ComponentLogView`, `ComponentLog`,
`ConnectionHeaderView`, `InfrastructureView`, `ProviderUsageView`, `PromptFiles`,
`ArchiveContent` und `ArchiveBlobs` liegen jetzt vollständig in Kotlin vor.
Die vorhandenen Kotlin-/Compose-Implementierungen von Toolkarten, Toolausgabe,
`SessionEditor`, `FormEditor` und `ComposerAttachments` bleiben die tatsächlichen
Implementierungen; es gibt keine Java-Legacy-Fassade.

Die Dokumentaufnahme behält maximal 16 Dateien, zusammen 4 MiB, Dateinamen mit
maximal 255 UTF-8-Bytes sowie unveränderte MIME-/Base64-Payloads bei. Archivzugriffe
bleiben begrenzt und prüfen die vorhandenen SHA-256-Integritätswerte. Originale
Anhangs-URLs werden nicht abgerufen. Ein fehlgeschlagener Import verändert den
Entwurf nicht. Request-IDs, Verschlüsselung, Versand und Retry wurden nicht geändert.

Logprojektion und Export behalten Sortierung, Quellenfilter, unveränderliche
Snapshots, stabile Zeilen-IDs und Scrollanker. GUI-Logeinträge kopieren weiterhin
nicht die gesamte Serverhistorie. Die Ansichten verwenden nur vorhandene Daten;
Rendering startet keine zusätzlichen Netzwerk- oder Statusabfragen.
Die Konversations-Phaseneinträge sind nun explizit nicht-null typisiert.

Native Grenzen bleiben bewusst erhalten: Drawable-Präfix außerhalb kopierbaren
Texts, Phasen-/Statusplatzierung, horizontale Verbindungsspalten,
Infrastruktur-Verkabelung und selektierbare Logkonsole. Dieser Kotlin-Abschluss
ist **keine vollständige Compose-Migration** und bedeutet nicht, dass die gesamte
App bereits Java-frei ist; gemeinsame Fachprojektionen und Stilhilfen außerhalb
dieses Schritts verbleiben teilweise in Java.

493 JVM-Tests sind erfolgreich; App-/Test-APK und Lint bestehen. Die neuen
Instrumentierungstests sind nur kompiliert, nicht auf einem Gerät ausgeführt
(siehe ADB-Einschränkung unten). `test_feature_kotlin_migration.py` schützt die
genannten Kotlin-Implementierungen zusätzlich in den datenbankfreien Source-Checks.

### Fortsetzung YOLO-620: weitere Compose-Inhalte und Fachprojektionen

Der unterbrochene Android-Prüflauf hatte 496 JVM-Tests erfolgreich abgeschlossen
und beide APKs gebaut; unterbrochen wurde die anschließende Lint-Analyse.
Der Lint-Schritt wurde separat erfolgreich nachgeholt, ohne den bestehenden
Arbeitsstand zurückzusetzen oder erfolgreiche Tests allein dafür zu wiederholen.

`ConnectionHeaderView` ist nun ausschließlich ein Composition-Host:
Spaltenbreite (vier Spalten pro Viewport), horizontales Scrollen, Symbole,
Sync-Markierung, Texte, Tooltips und Navigation sind Compose. Ein neuer Callback
wird auch bei unveränderten Anzeigedaten übernommen, ohne den Scrollzustand
zurückzusetzen. `ConnectionHeader` und das immutable Tooltip-Modell sind Kotlin.
`ProviderUsageView` rendert Texte und Kontingent-/Zeitbalken ebenfalls vollständig
in Compose. Ein vorab erzeugter `ProviderUsageRow` enthält weder mutable JSON-Daten
noch einen Clock-/API-Zugriff. Recomposition startet weder Reads noch Detaildialoge.
Auch die Provider-Projektion ist Kotlin.

Die Logkonsole verwendet jetzt `LazyColumn` und `SelectionContainer` statt
`ListView` und `TextView`. Filter, Export und das Nachladen älterer Einträge sind
explizite Compose-Aktionen; Offline-/Ladesperren behalten ihre konkreten Gründe.
Stabile Quellen-/Sequenzschlüssel erhalten den Scrollanker beim Einfügen neuer
Zeilen; am Listenanfang folgt die Ansicht den neuesten Einträgen. Der Effekt-Key
vergleicht Zeilenlisten nach Identität, damit GUI-Updates nicht die ganze
Serverhistorie vergleichen. Der bestehende Logexport bleibt unverändert.

`ProjectEngineer`, `ProjectRelease`, `ProjectSync` und `SectionBackground` sind
ebenfalls Kotlin; ihre Java-Aufrufer und vorhandenen Tests bleiben kompatibel.
Die Vertragsregeln für Sync-Belege und Release-Formularwerte bleiben erhalten,
einschließlich bisheriger Java-Trim-/UTF-8-Regeln. Die Artwork-Darstellung bleibt
eine explizite native Drawable-Grenze.

Zusätzliche Tests: `ProviderUsageProjectionTest`, `ProviderUsageComposeTest`,
`ConnectionHeaderComposeTest` und `ComponentLogComposeTest`; der bestehende
`AppFlowTest` prüft die migrierten Inhalte nun über Compose-Semantik statt über
private native Child-Hierarchien. Die Instrumentierung bleibt ohne autorisierte
ADB-Verbindung auf das Kompilieren beschränkt.

Der geprüfte Stand dieser Fortsetzung umfasst 496 erfolgreiche JVM-Tests,
App- und Test-APK, Lint und Preflight. Der Read-Boundary-Test verweist auf
`ProjectSync.kt` und prüft dort weiterhin dieselben Statusanforderungen.

### Abschluss der sieben verbliebenen Java-Produktionsdateien

`FactoryStyle`, `Infrastructure`, `IntentFlow`, `IntentState`, `ProjectAutomation`,
`OverviewLane` und `OverviewMotion` sind nun vollständig Kotlin. Ihre
Java-Implementierungen wurden entfernt; es gibt keinen Java-Legacy-Unterbau.
Die bestehende Android-/JVM-Testbasis ist inzwischen ebenfalls vollständig nach
Kotlin portiert: 59 Java-Dateien mit 274 JVM-Tests und 110 Instrumentierungstests.
`IntentFlowTest`, `AppFlowTest` und `ContractTest` wurden fachlich aufgeteilt;
gemeinsame Instrumentierungshelfer liegen in `AppFlowFixture` und `ContractFixture`.
Alle Android-Quelldateien einschließlich Tests bleiben unter 801 Codezeilen.
Der vorhandene Source-Check verhindert Java-Dateien jetzt in sämtlichen Source-Sets.
Die vom Smoke-Skript angesprochenen Rust-Server-Testmethoden bleiben in `AppFlowTest`.

`IntentFlow` enthält die gemeinsame Zustands-/Indexgrenze und die bisherigen
Java-Einstiegspunkte. Die tatsächliche Aktions-, Lauf-/Phasen-, Session- und
Overview-Projektion liegt in `IntentFlowActions`, `IntentFlowRuns`,
`IntentFlowSessions` und `IntentFlowOverview`. `InfrastructureResources` enthält
die gemeinsame Ressourcenformatierung. Fachliche Implementierungen wurden
aufgeteilt, nicht in eine neue Sprache vor einem unveränderten Monolithen gekapselt.
Auch die formatierte Fassung bleibt bei maximal 785 Codezeilen je neuer Datei.

`generate-intent-states.py` erzeugt jetzt `IntentState.kt` aus dem unveränderten
gemeinsamen TSV-Vertrag. `--check` prüft diese Kotlin-Ausgabe deterministisch ohne
Compiler oder Android-SDK. Der separate alte `--verify-java`-Pfad ist entfernt:
`IntentStateContractTest` führt stattdessen das tatsächlich kompilierte Kotlin-Enum
gegen sämtliche Zustandskennungen, Bezeichnungen, Aktions-/Aufmerksamkeitsregeln,
Farben, Meilensteine und Erklärungen aus. Diese Prüfung gehört zum vorhandenen
Android-JVM-Testlauf und zur Android-CI, nicht zum plattformunabhängigen Source-Check.
Die bisherigen Java-Aufrufer behalten Felder, Record-artige Zugriffsmethoden und
statische APIs über explizite `@JvmField`-/`@JvmStatic`-Grenzen.

Die Umstellung behält Java-Blankness/Trim-Regeln ausdrücklich bei; insbesondere
wird NBSP nicht versehentlich als leerer Diagnose-/Anzeigetext verworfen.
Optionale Navigationsdaten und eine nicht gewählte Runner-Detailansicht werden
nicht durch neue Null-Prüfungen zur Aufrufvoraussetzung. Zusätzliche Regressionen
stehen in `RemainingMigrationCompatibilityTest`; Source-Checks verhindern neue
Java-Produktionsdateien. Request-IDs, Drafts, Verschlüsselung, Outbox und
Factory-Protokolle wurden in diesem Schritt nicht geändert.

Abschlussprüfung im normalen Checkout ohne Staging-Konfiguration: frischer
App-Build, Test-APK und Lint erfolgreich; 501 JVM-Tests ohne Fehler oder
übersprungene Tests. Preflight einschließlich Größen-/Generator-/Source-Checks
sowie 38 Tests der angepassten Preflight-Planung sind erfolgreich.
Geräte-/Emulatortests wurden wegen der bestehenden ADB-Einschränkung nicht erneut
versucht. Es wurden weder Factory-Dienste noch Testdatenbanken gestartet.

Noch nach Compose zu migrieren sind native Projekt-/Navigations-/Overview-Inhalte;
auch die weitere Repository-/ViewModel- und Coroutine-Aufteilung bleibt offen.

### Weitere Compose-Inhalte: Infrastruktur, Projektidentität und Tooltips

`InfrastructureView` ist jetzt ein reiner Composition-Host. Karten, Überschriften,
Status, Fakten, Klickaktionen, Arbeitsanimation und die gesamte Verkabelung werden
in Compose erstellt; es gibt keine nativen Karten-/Textwidgets oder `AndroidView`
im Renderer. Der vorhandene äußere Activity-Scrollhost bleibt eine Plattformgrenze.
Die Karten behalten ihre physisch links liegende Zweidrittelbreite und den
gemeinsamen rechten Kabelkanal unabhängig von RTL-Text. Die Rundbrücken erhalten
weiterhin die Farbe der überquerenden Leitung; die darunterliegende Leitung
bleibt sichtbar. Überzählige Endpunkte werden nur auf der äußersten Schiene
gebündelt. `InfrastructureTopology` enthält die datenbankfreie Geometrie.
`drawWithCache` berechnet die Schienen bei Layoutänderungen, nicht für jedes
Animationsframe neu. Heartbeats ohne Darstellungsänderung bauen die Karten
nicht neu auf, übernehmen aber die aktuellen Daten und den neuesten Klickcallback.

`HeaderProjectIdentityView` rendert Projektlogo oder Kürzel einschließlich Tooltip
in Compose; der Header-Slot dient nur der Platzierung. Die bisherigen Logo-Pixel,
Alternativtexte, maximale Kürzelbreite und der Abstand zum Titel bleiben erhalten.
`InfoTooltipContent` übernimmt strukturierte und einfache Info-/Status-Tooltips
in Compose. Der native `PopupWindow` bleibt ausschließlich die Fenster-/Ankergrenze.
Lifecycle- und Saved-State-Owner werden vor dem Messen der Composition vom Anker
übernommen; beim Entfernen des Ankers wird das Popup geschlossen. Die Inhalte
behalten fette Überschriften, wortgetreue Texte, Ressourcen-/Sync-/Aktivitäts-
abschnitte und die Statusfarben. Zusätzliche strukturierte Abschnitte werden
ebenfalls vollständig dargestellt.

`InfrastructureTopologyTest` prüft leere Topologien, schmale/breite Geometrie,
Endpunktfarben, echte Kreuzungen und Bündelung. Die bisherigen nativen
Hierarchie-/Zeichenprüfungen wurden nach `InfrastructureComposeTest`,
`IdentityAndTooltipComposeTest` und `ConnectionHeaderComposeTest` übertragen:
echte Compose-Pixel, Geometrie, explizite Navigation, unveränderte Logos, Literaltext
und Popup-Lifecycle. Drei neue JVM-Geometrietests sind erfolgreich; die neuen
Gerätetests werden ohne autorisierte ADB-Verbindung nur kompiliert.

Dies ist weiterhin **kein Gesamtabschluss der Compose-Migration**. Insbesondere
Drawer (außer Projektauswahl), Projekt-/Intent-/Chatlisten, Overview sowie Teile
der Release-/Sync-Seiten und gemeinsam verwendete native Aktions-/Statuswidgets
enthalten weiterhin native UI-Inhalte. Die abgeschlossene Java-/Kotlin-Umstellung
und diese zusätzlichen Compose-Renderer dürfen damit nicht gleichgesetzt werden.

### Fortsetzung: Willkommen, Anmeldung und Projektauswahl

Willkommens-Kacheln, Artwork, Anmeldefelder, Validierungsfehler, Status und
Abbruch-/Anmeldeaktionen werden durch `OnboardingScreen` und `LoginScreen`
vollständig in Compose dargestellt. `ActivityOnboarding` mountet ausschließlich
Compose-Inhalte und verbindet explizite Aktionen mit der bestehenden Anmeldung.
`LoginFormState` hält Eingaben und Auswahlpositionen synchron; der Schlüssel wird
nicht in Saved State gespeichert und nicht durch `LoginRequest.toString()`
ausgegeben. Wiederholung, Abbruch, ausstehende Aufträge und das Speichern erst
nach erfolgreicher Anmeldung bleiben im bestehenden `SignInAttempt`.
Arbeits-, Warte- und Fehlerhinweise verwenden die gemeinsamen Statusfarben.
Artwork wird außerhalb des UI-Threads geladen.

`ProjectChooserScreen` ersetzt den nativen Spinner einschließlich Dropdown-Inhalt.
Projektname, unveränderte Logo-Pixel, deaktivierter Platzhalter, Statussymbole,
Animationen und Tooltips bleiben erhalten. Öffnen und Schließen des Dropdowns
führen keine Auswahl oder Persistierung aus; nur der Klick auf ein Projekt ruft
den bisherigen `chooseProject`-Pfad auf. Die native Drawer-Grenze stabilisiert
vor dem Öffnen nur die Platzierung. Logos werden erst für komponierte Inhalte
im Hintergrund dekodiert. Statusdaten kommen aus dem vorhandenen Snapshot,
nicht aus zusätzlichen Requests.

Drei `LoginFormStateTest`-JVM-Tests sichern Validierung, ursprüngliche
Trim-Semantik, letzte Eingabe, Auswahlpositionen und gesperrte laufende Versuche.
`LoginComposeTest` und `ProjectChooserComposeTest` ergänzen sechs Gerätetests
für explizite Aktionen, Maskierung, Abbruch, Dropdown-Zurücknavigation,
Platzhalter, Logo-Pixel und Aufmerksamkeitssymbole. Bestehende App-Flows greifen
für diese Inhalte auf Compose-Semantik statt native Widget-Hierarchien zu.
Gerätetests bleiben wegen ADB `unauthorized` auf Kompilierung beschränkt.
Drawer-Rest, Listen, Overview und Teile der Release-/Sync-Seiten sind weiterhin
zu migrieren; dies ist kein Gesamtabschluss.

### Weitere Fortsetzung: Drawer, Listen, Overview, Release und Sync

Die im vorherigen Abschnitt genannten UI-Inhalte wurden jetzt umgesetzt:

- Drawer: `NavigationContent` rendert Zeilen, Auswahlmarker, Zähler,
  Aufmerksamkeitssymbole, getrennte Plus-Aktionen, Agentensymbole,
  Projektpause und die bereichsspezifischen Headeraktionen in Compose.
  `NavigationCounts` begrenzt Agentenzähler auf die Metadaten des ausgewählten,
  verbundenen Projekts. Bestehende Hintergrundlesepfade bleiben erhalten;
  Composition löst keine Status- oder Zählerabfrage aus.
- Projekt-/Intent-/Chat-/Agentenlisten: native Karten, Filter und Suchfelder
  sind ersetzt. `CollectionFilters` verwendet ein kanonisches `TextFieldState`;
  Suche erfolgt nur über die explizite IME-Aktion. Filter behalten 44 dp Höhe,
  gleiche Breiten, 6 dp Abstand und den blauen Auswahlbalken. Karten behalten
  Referenz-/Statuspille, Originaltexte, Metadaten, Anhang-/Tokenzahlen,
  transluzenten Hintergrund und den 3 dp Statusstreifen.
- Overview: Köpfe, Verbinder, Erweiterung ab 20 Karten, Validierungshinweis,
  Kacheln, Meilensteine, Annahmeaktion und Session-Vorschau sind Compose.
  Stilspannen der Vorschau bleiben erhalten. Pager, vertikale Scrollgrenzen und
  die vorhandene 650-ms-Bewegungsplatzierung bleiben native Plattformgrenzen,
  ohne native Inhaltswidgets. `OverviewMotion.Snapshot` und seine Ghosts halten
  Compose-Inhalte explizit nur bis zur Freigabe ihrer Animationsreferenzen.
  Abgebrochene Pre-Draws und Animationen geben diese Referenzen ebenfalls frei;
  normale entfernte Karten entsorgen ihre Composition sofort.
- Releases: Verlaufskarten, Hinweise, Seitennavigation und das gesamte
  Manifestformular sind Compose. `ReleaseFormState` hält Text direkt in
  `TextFieldState`, optionale Bool-Werte weiterhin dreistufig und die explizite
  Runnerauswahl getrennt. Validierung verwendet unverändert `ProjectRelease.value`.
  Fehler behalten Eingaben. Manifestaktualisierung, erhaltene Werte,
  Request-ID-Erzeugung, Bestätigung und Versand bleiben im bisherigen Aktionspfad.
  Das Ausgabedialogfenster war bereits Compose.
- Sync: Inhalte einschließlich zweispaltiger Karten, voller zugänglicher
  Commit-IDs, Statusanimationen, lokaler Kopien, Reparaturaktionen und
  Integratoraktion sind Compose. Live-Statusdaten aktualisieren denselben
  Composition-Host im vorhandenen Scrollviewport; sie ersetzen nicht mehr
  den Seiteninhalt. Revisionsprüfung und erneute Prüfung vor der bestätigten
  Reparatur bleiben unverändert.

Alte Karten-, Filter- und Such-Widgetbuilder sind entfernt, nicht hinter
Compose-Hüllen weiterverwendet. Source-Regressionen verbieten ihre Rückkehr
in diesen Renderer-/Seitenpfaden. App-Flow-Prüfungen verwenden nun tatsächliche
Compose-Semantik und Pixel statt native Child-Positionen.

Prüfungen dieser Fortsetzung: vier neue Release-Formular-JVM-Tests,
zwei neue projektbezogene Zähler-JVM-Tests und 24 gezielte bestehende
Overview-/Dismissal-/Release-/Sync-/Navigations-JVM-Tests erfolgreich.
App-APK, Test-APK, Lint und datenbankfreier Preflight erfolgreich.
Acht neue Compose-Gerätetests einschließlich Formularinteraktion,
Nested Actions und Freigabe entfernter Overview-Compositions werden nur
kompiliert; ihre Ausführung bleibt durch ADB `unauthorized` blockiert.
Keine Testdatenbank, Factory-Dienste, Git-Aktionen oder Übergabe gestartet.

Dies schließt die hier benannten Inhaltsbereiche, nicht sämtliche ursprünglichen
Gesamt-Akzeptanzkriterien ab. Insbesondere gemeinsame Activity-Header,
weitere Detail-/Projektkonfigurationsinhalte und die restliche
Repository-/ViewModel-/Coroutine-Aufteilung bleiben erhaltene Folgearbeiten.

### Fortsetzung: gemeinsame Header und Projektkonfiguration

`HeaderTitleView` rendert die gemeinsamen Titel einschließlich Literaltext,
Ellipsierung, Tooltip und Accessibility-Heading in Compose. Zurück, Navigation,
Chat-Anlage und Aktualisieren verwenden `NavigationActionView`. Die vorhandenen
Header-Slots bleiben ausschließlich Platzierungsgrenzen für unabhängige Inhalte.
`PageLoadingOverlay` setzt für Compose-Aktionen einen eigenen, beobachtbaren
Ladeblocker und lässt Zurück verfügbar. Beim Entfernen des Overlays wird nur
dieser Ladeblocker aufgehoben; parallel aktualisierte fachliche Blocker bleiben
wirksam. Es werden keine privaten Compose-Unterviews als Geschäftsstatus benutzt.

Projekteinstellungen, Auswahl zwischen Anlage und Desktop-Import,
beide Schritte der Projektanlage, Logo-Vorschau und Footer sind Compose.
Der Desktop-Import bleibt auf Android ausdrücklich deaktiviert.
`ProjectConfigurationViewModel` besitzt die kanonischen `TextFieldState`-Entwürfe
statt Activity-Maps und nachträglicher Widget-Save-Callbacks. Derselbe Entwurf
bleibt bei Screen-Wechsel und Activity-Neuerstellung im ViewModel erhalten,
ohne Projektinhalte in `SavedStateHandle` oder Bundles zu speichern.
Validierung, Trim-/Kürzelregeln, verwaltetes Repository, Basisbranch, erwartete
Revision und Request-ID-Felder bleiben kompatibel. Erfolgsantworten entfernen
nur den Entwurf zur passenden Request-ID, wenn seine Eingaben seither unverändert
sind; neuere Eingaben und andere Factory-Scopes bleiben erhalten.

`ProjectLogoRepository` übernimmt begrenztes Stream-Lesen, MIME-Prüfung,
Sampling, mittigen quadratischen Zuschnitt und PNG-Normalisierung auf IO.
Streams und temporäre Bitmaps werden auch im Fehlerfall freigegeben.
Der ViewModel-Coroutine-Scope überlebt die Activity-Neuerstellung, verhindert
parallele Imports desselben Entwurfs und verwirft beziehungsweise beendet Arbeit
für eine inzwischen gewechselte Factory. Ein fehlgeschlagener Import behält
das bisherige Logo und die übrigen Eingaben.

Die Werte-/Secrets-Tabelle ist einschließlich Maskierung, dreier Textspalten,
Originaltext-Tooltips, Factory-Überschreibungskennzeichnung und zeilenbezogener
Aktionen Compose. `readProjectValues` führt den bestehenden GET auf IO aus;
`ProjectValuesLoader` hält den Lesezustand und den abbrechbaren Leseauftrag im
ViewModel-Scope. Composition und State-Collector starten keine Requests oder
Wiederholungen. Beim Verlassen einer Seite werden Auftrag und volatile
Tabellendaten verworfen. Späte Antworten dürfen keine andere Seite oder
Projektabfrage überschreiben. Bearbeiten, Löschen und Berechtigungsregeln der
bereits bestehenden Mutationsdialoge wurden nicht verändert.

Prüfungen: 14 neue JVM-Tests erfolgreich (acht Projektentwurf-/Logo-Zustands-
und Eingabegrenzentests, vier Werte-Lesezustands-/Repositorytests, zwei
Header-Aktionsregeln). Beide APKs, Lint und datenbankfreier Preflight erfolgreich.
Acht neue Gerätetests für Header/Overlay, Projektformulare, Werte-Maskierung,
explizite Aktionen sowie Logo-Pixel/Stream-Lebensdauer sind kompiliert.
Ihre Ausführung bleibt durch ADB `unauthorized` blockiert; kein neuer
ADB-Versuch, keine Testdatenbank und keine Factory-Dienste wurden gestartet.

Weiter offen sind unter anderem die generische native Zusatzaktions-Fabrik
`ActivityHeader.actionButton`, weitere Header-Statuspillen,
Detail-/History-Inhalte in `ActivityIntentDetails` und weitere Activity-gebundene
Lese-/Mutations-Executor. Diese Fortsetzung schließt die Gesamtmigration
ausdrücklich noch nicht ab. Keine Git- oder Übergabeaktionen.

### Fortsetzung: Zusatzaktionen, Phasenstatus und Intent-Details

Die gemeinsame `ActivityHeader.actionButton`-Fabrik erzeugt jetzt echte
Compose-Aktionen statt `ImageButton`. Alle Aufrufer einschließlich
Session-Auswahl, Cleanup, Archivmenüs, Draft-Löschen und Annahme verwenden
`NavigationActionView`. Menübindung schreibt den Compose-Aktionscallback;
die unbenutzte native Click-Listener-Bindung ist entfernt. Bei jedem Klick
werden fachlicher Blocker und Ladeblocker erneut aus dem aktuellen Zustand
geprüft, auch wenn die Composition noch einen älteren Callback hält.

`PhaseSelectorView` ist nun ein reiner Composition-/Fensteranker.
Selektor, beide Symbole, Hintergründe und Statuspille sind Compose.
`PhaseStatusState` ersetzt den bislang als Statusspeicher verwendeten
`TextView`. Die vorhandenen Entry-/Versuch-Callbacks bleiben erhalten und
laufen nur nach expliziter Auswahl. Leere Entry-Listen entfernen den Selektor,
nicht einen weiterhin gültigen Status. Zwei gleichgewichtige Layoutbereiche,
64 dp Selektorhöhe, 8 dp Rand und Ellipsierung bei großer Schrift bleiben erhalten.
Der native PopupWindow-Anker erhält die tatsächlich gemessenen Compose-Bounds
des Selektors statt die Geometrie der ganzen Statuszeile; physisch linke und
rechte beziehungsweise RTL-Ausrichtung sind separat getestet.

Intent-Details zeigen Status, Markdown oder wortgetreuen selektierbaren Prompt,
Modell-/Runnermetadaten, Routinghinweise, Recovery-Informationen und Verlauf in
Compose. Gesprächstitel/-status ohne Intent, Wartehinweise und der
Factory-Agent-Hinweis sind ebenfalls Compose. Factory-Historienzeilen tragen
den petrolfarbenen Herkunftsbalken links; Fehler-/Warn-/Erfolgsfarben und
explizite OpenCode-Links bleiben erhalten.

`IntentDetailsRepository` führt die bisherigen History- und optionalen
Modell-GETs auf IO aus und projiziert History-Daten unveränderlich.
`IntentDetailsViewModel` besitzt Cursor, Zeilen, Lade-/Fehlerzustand und
page-spezifische Coroutine-Jobs. Composition startet keine Requests.
Der erste Verlauf wird wie zuvor nur online automatisch gelesen;
weitere Seiten und Wiederholungen verlangen einen Klick. Laufende Reads
werden nicht doppelt gestartet. Fehler behalten Zeilen und Cursor.
Beim Verlassen oder Wechseln der Seite werden Jobs abgebrochen und alte
Antworten abgewiesen. Ein optionaler Modellfehler blockiert den Verlauf nicht.
`ActivityIntentHistory` mit seinem Executor-/Widget-Mischpfad ist entfernt,
nicht weiter hinter einer Compose-Fassade aktiv.

Prüfungen: elf neue JVM-Tests erfolgreich (sieben History-/Read-Scope- und
Repository-Verträge, zwei Phasenstatus-Verträge, zwei Popup-Bounds-Verträge).
Beide APKs, Lint und datenbankfreier Preflight erfolgreich.
Sieben neue beziehungsweise übertragene Compose-Gerätetests prüfen
Phasengeometrie bei schmalen/breiten Layouts und großer Schrift, Originalfarben,
Menüs/Versuche, aktuelle Headercallbacks und Blocker, Literaltext sowie
unabhängige History-Aktionen. Bestehende native App-Flow-/Phasentests greifen
für die migrierten Inhalte auf Compose-Semantik und tatsächliche Bounds zu.
Gerätetests werden wegen ADB `unauthorized` nur kompiliert; kein neuer
ADB-Versuch, keine Testdatenbank und keine Factory-Dienste wurden gestartet.

Noch offen sind insbesondere weitere Gesprächs-Footer-/Vorbereitungselemente,
Archiv-/Integrator-Inhalte und verbleibende Activity-/Dialog-Executor.
Diese Arbeit ist weiterhin kein Gesamtabschluss der ursprünglichen Migration.
Keine Git- oder Übergabeaktionen.

### Fortsetzung: verbliebene Inhaltswidgets und abbrechbare Reads

Die Gesprächsaktionen einschließlich „Ohne Umsetzung abschließen“, die
Verlaufspaginierung, Subagent-Auswahl, Vorbereitungsfehler und leeren Archive
verwenden Compose-Inhalte. Die Verlaufspaginierung hält ihren Titel während
des Ladens stabil, zeigt einen Compose-Aktivitätsindikator und vermittelt
Lade-/Offlineblocker in der Semantik und im Tooltip. Der manuelle
125-ms-Handler für ein natives TextView-Ladezeichen ist entfernt.
`ConversationActionView` prüft bei der tatsächlichen Ausführung den aktuellen
Blocker und verwendet den aktuellen Aktionscallback, nicht eine veraltete
Composition. Scrollcontainer, Follow-Verhalten und Anker bleiben im bisherigen
Viewport; dessen Hinweis und Sprungaktion sind nun Compose.

Integrator-Status, Retry und Git-/Validierungshinweise, Factory-Automationsblöcke,
Übergaben, Detailtexte und Aktiviert-/Deaktiviert-Symbole sind Compose.
Ausklappen ändert ausschließlich den lokalen Disclosure-Zustand; vollständige
Logs werden erst durch ihre explizite Aktion geladen. Der vollständige Originaltext
bleibt separat von der begrenzten Vorschau erhalten. Factory-Herkunft ist petrol,
mit linkem Balken für Aufträge und rechtem Balken für Übergaben.
Runner-Arbeitsmeldungen und technische Details werden ebenfalls in Compose
dargestellt; Read- und Zustellfehler behalten getrennte Details.

Inline-Rückfragen behalten FormEditor, Draftpersistenz, Bilder und Versandpfad;
ihre Erläuterungen, Ressourcen und expliziten Annahme-/Antwortaktionen sind
ebenfalls Compose. Allgemeine Seitenaktionen und selektierbare Seitentexte
rendern keine nativen Buttons oder TextViews mehr. Unbenutzte native
Row-/Spinner-/Input-Fabriken sind entfernt. Das ntfy-Feld verwendet einen
kanonischen `TextFieldState` aus `PushSettingsViewModel`; Factory-Wechsel teilen
keine Topicentwürfe und Aktionen lesen die letzte Änderung synchron.

`NavigationLoad` verwendet einen Coroutine-Job statt FutureTask/Executor.
Navigationswechsel und Lifecycle-Abbruch unterbrechen blockierende Reads;
die ThreadLocal-Zuordnung bleibt auf den Transportaufruf begrenzt.
Verzögerte UI-Zustellungen werden weiterhin verworfen, ohne davon unabhängige
Schreibzustellungen zu verwerfen. Ein Verbindungsabbau wird außerhalb des
UI-Threads ausgeführt und überlebt die Beendigung des Activity-Scopes.
Der separate Activity-Navigations-Executor ist entfernt.

Dateivorschau-, Validierungs- und Release-Logdialoge verwenden eigene
Coroutine-Read-Scopes mit `runInterruptible(Dispatchers.IO)` statt eingereichter
Executor-/Handler-Aufträge. Schließen unterbricht einen laufenden Read,
Abbruch wird nicht als Ladefehler gemeldet, und Ergebnisse geschlossener
Dialoge werden nicht dargestellt. Mutationen bleiben davon getrennt.
Der Transcript-Aktivitätsindikator beobachtet den Lifecycle als Compose-Zustand;
sein Effekt endet beim Stoppen oder Verlassen der Composition.

Beim Prüfen des Archivpfads wurde außerdem ein Kotlin-Portierungsfehler behoben:
Ein gespeicherter Blob wurde bisher durch `inline!!` abgewiesen, obwohl er
absichtlich keine Inlinebytes besitzt. `PreviewBitmapSource` modelliert Datei
und Inlinebytes als getrennte Alternativen; ungültige Bilddecodes liefern einen
konkreten Fehler statt einer vorzeitigen Kotlin-Nullprüfung.

Prüfstand: 19 fokussierte JVM-Tests erfolgreich (neun Navigationsverträge,
drei Automationsvorschauen, zwei Push-Draftverträge, zwei Runner-Projektionen,
drei Bildquellenverträge). Neue Compose-Verträge sichern frische Aktionsblocker,
Callbackwechsel und explizite Disclosure-/Volltextaktionen ab. Bestehende
Viewport-/App-Flow- und Dialogtests sind an Compose beziehungsweise die neue
Read-Grenze angepasst. Gerätetests bleiben ausschließlich kompiliert;
ADB wird wegen `unauthorized` nicht erneut angesprochen.

### Abschluss: Activity-/Preview-Arbeit, Werte-Mutationen und Dokumentexport

Die vorherigen Abschnitte halten historische Zwischenstände fest. Die zuletzt
offenen Ausführungspfade sind jetzt migriert; unter den Kotlin-Produktionsquellen
gibt es keine ExecutorService-, Executors- oder Future-Ausführung mehr.
Die Activity besitzt keine zentralen Worker und keine Shutdown-Aufrufe mehr.
Hintergrund-Reads laufen als lifecycle-gebundene `NavigationLoad`-Coroutines
mit begrenzter IO-Parallelität. Der Transport behält seine Unterbrechungs-,
Connection- und Zustellungsgrenzen; nach Zerstörung einer Activity werden
abgebrochene Reads nicht mehr als UI-Ergebnis zugestellt.

`FactoryOperations` trennt diese Reads von angenommenen Mutationen:
`SerialOperations` verarbeitet letztere prozessweit in Eingangsreihenfolge,
ohne Activity-/Dialog-Lifecycle-Abbruch und ohne automatischen Replay.
Ein fachlich fehlgeschlagener Auftrag stoppt nachfolgende Aufträge nicht.
Ein beendeter Consumer lehnt neue Arbeit ab und meldet noch nicht gestartete
Aufträge ausdrücklich als solche. Die bestehende Outbox-Zustellung verwendet
diese Mutationsebene; ihr persistenter Pending-Datensatz, Request-IDs,
Receipt-Prüfung und fachliche Retry-Entscheidungen bleiben unverändert.
Aufwendige Reads können angenommene Mutationen nicht mehr in der alten
gemeinsamen Activity-Worker-Queue blockieren.

Die Werte-/Secrets-Dialoge reichen Requests an `ProjectValueMutation` weiter,
anstatt selbst Thread-/Handler-Aufträge zu besitzen. Der beobachtbare
Operationszustand enthält Busy, konkrete Ablehnung, Verbindungsunterbrechung
oder Erfolg. Doppelklicks senden nicht erneut. Ein Transportabbruch erlaubt
keinen weiteren Send auf derselben Operation; der Nutzer lädt die Liste neu.
Eine explizite HTTP-Ablehnung erlaubt die korrigierte Eingabe, ohne selbst
eine Wiederholung zu starten. Werte werden vor dem Erfolgssignal und auch
nach Fehlern aus dem Request-Body entfernt. Es gibt keine Vault-, Bundle-,
SavedState- oder Outbox-Ablage von Secrets für diese direkten Mutationen.
`ProjectValueMutationsViewModel` verbindet neu erstellte Dialoge wieder mit
derselben laufenden oder unterbrochenen Operation. Ein erfolgreicher Request
lädt ausschließlich die weiterhin offene passende Factory-/Projektliste neu;
andere Scopes oder bereits verlassene Seiten starten keinen Refresh.

`DocumentExportRepository` besitzt UTF-8-Streams und deren Schließen auch im
Fehlerfall. `ArchiveExportRepository` besitzt Blob-Download, exakte Bytekopie,
temporäre Dateibereinigung und die erwartete Export-ID beim Entfernen des
Chooser-Datensatzes. Ein älterer Abschluss entfernt keinen neueren Export.
`LogExportState` hält Chooserzustand und einmalig konsumierte Ergebnisse über
Rotation hinweg im ViewModel. Angenommene Log-/Archivschreibaufträge laufen
außerhalb des UI-Scopes bis zum Ergebnis; es gibt keinen automatischen Replay.
Doppelte Activity-Ergebnisse schreiben denselben Archivexport nicht nochmals.
Der Export benutzt den Application-Resolver, keinen im Worker gehaltenen
Activity-Resolver.

Bildvorschauen verwenden `ImagePreviewRepository`: temporäre Downloads werden
auch nach Fehler oder Abbruch entfernt, und dekodierte Bitmaps erst dann an
das Fenster übergeben, wenn es diese ausdrücklich annimmt. Abgewiesene späte
Ergebnisse werden recycelt. Schließen des Fensters beendet den Read.
Thumbnail-Lesen und Dekodieren sind lifecycle-gebundene Coroutine-Arbeit;
temporäres Umhängen desselben Hosts führt weder zu erneutem Byte-Lesen noch
zum Verwerfen eines bereits laufenden Ergebnisses.

Prüfungen dieses Abschlusses: 32 gezielte JVM-Tests erfolgreich, darunter
FIFO-/Abbruchgrenzen, Mutationsergebnisse und Secretbereinigung, rotationsfeste
Ergebniszustellung, exakte UTF-8-/Binärexporte, Streams/temporäre Dateien,
Export-ID- und Factory-Schutz sowie Scope-begrenztes Nachladen.
App-APK, Test-APK, Lint und datenbankfreier Preflight erfolgreich.
Neue Instrumentierungstests prüfen zusätzlich die Bitmap-Übergabe,
Recycling bei abgewiesenen Ergebnissen und Dateibereinigung bei Decodefehlern;
die vorhandenen Thumbnail-/Dialog-/Dokumenttests sind angepasst und kompiliert.
Source-Guards verhindern die Wiedereinführung der entfernten Worker-Pfade.

Die benannten Implementierungsrestarbeiten sind abgeschlossen. Weiterhin
ausstehend ist die Android-Geräteabnahme einschließlich Chat-/Scrollzustand,
Foreground-Service, Update und Prozessneustart. Native Scroll-, Platzierungs-
und Fensterhosts bleiben begründete Grenzen um Compose-Inhalte.
Keine Git-, Push-, Übergabe-, Merge- oder Deploymentaktionen.

Der Kotlin-Foreground-Service bleibt ein optionaler `dataSync`-Service, verwendet
die dazugehörige Berechtigung und beendet sich über `onTimeout`. Die
Android-Laufzeitprüfung gehört noch zur Geräteabnahme.
Es wird kein WorkManager als Ersatz für Echtzeitverbindungen eingeführt.

## Prüfungen

```sh
python3 scripts/preflight.py
python3 -m unittest discover -s android/tools -p 'test_*.py'
cd android
./gradlew --no-daemon :app:testDebugUnitTest :app:assembleDebug :app:lintDebug
./gradlew --no-daemon :app:assembleDebugAndroidTest
```

`checkKotlinSize` läuft vor jedem Android-Build und bei `check`; dieselbe Prüfung
ist Teil der datenbankfreien Source-Checks im Preflight. Sie begrenzt konservativ
die **gesamte Kotlin-Datei auf 800 Codezeilen**, also auch jede darin enthaltene
verschachtelte, lokale oder anonyme Klasse und Top-Level-Code. Das gilt für alle
Source-Sets einschließlich Kotlin-Tests. Leerzeilen und Kommentare zählen nicht;
mehrzeilige String-Inhalte zählen. Produktions- und Testcode werden normal lesbar
formatiert; die Grenze ist kein Anlass, Anweisungen zu verdichten.

Instrumentierungstests benötigen ein Android-Gerät oder einen Emulator.
Die reine Kompilierung der Test-APK führt keine Instrumentierungstests aus.
Der Read-only-AVD-Versuch in der Fortsetzung erreichte keine autorisierte
ADB-Verbindung (`unauthorized`). Es wurden keine Instrumentierungstests darin
ausgeführt; das AVD wurde ohne Snapshot-Speicherung beendet.
Dieser fehlgeschlagene externe Versuch wurde bei der Chat-Fortsetzung nicht
wiederholt. Neue Instrumentierungstests werden kompiliert, aber ohne autorisierte
ADB-Verbindung nicht ausgeführt.
Keine Testdatenbank und keinen Factory-Dienst für diese Prüfungen starten.
