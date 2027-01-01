# Android-Client

Kotlin-App unter `android/`, Android 8/API 26 oder neuer. Das Modul `:app`
enthält den Android-Einstieg und die Android-spezifischen Integrationen.
`android/shared/src/commonMain` enthält plattformunabhängige Fachlogik und
Compose-Multiplatform-Komponenten. Gemeinsame Verhaltenstests liegen in
`commonTest`. Für diese Quellen keine Android- oder JVM-APIs verwenden.

Die sprachübergreifenden Verträge im Verzeichnis `shared/` am Repository-Stamm
bleiben die gemeinsame Quelle für Rust und Kotlin. Änderungen an den
Intent-Zuständen dort vornehmen und `python3 scripts/generate-intent-states.py`
ausführen. Die mobilen Clients verwenden den generierten Kotlin-Code gemeinsam.

Im Verzeichnis `android/` führt `./gradlew :shared:testAndroidHostTest :app:testDebugUnitTest`
die gemeinsamen und Android-spezifischen Unit-Tests aus. Für die vollständige
App-Testsuite Ubuntu mit JDK 17 und einem Linux-Android-SDK verwenden, wie in der
CI. Auf Windows-Rechnern den Befehl aus WSL im selben Worktree ausführen und
`JAVA_HOME` und `ANDROID_HOME` auf die Linux-Installationen in WSL setzen.
Robolectrics native Windows-Bibliothek liest im `BitmapRegionDecoder` das
POSIX-Feld `FileDescriptor.fd` statt des Windows-Handles. `_fstat64` bricht
damit den JVM-Testprozess ab (`0xC0000409`). In der Linux-Testumgebung bleiben
der native Grafikmodus und sämtliche Tests aktiv.

Unter macOS mit Xcode
kompiliert `./gradlew :shared:compileKotlinIosArm64 :shared:iosSimulatorArm64Test`
das gemeinsame Modul für iOS-Geräte und testet es im Simulator.

### Zuständigkeiten der mobilen Module

- `:shared` enthält unter anderem Projektkonfiguration, Projektwerte,
  Übersichtskarten, Session-Navigation und die Zustände für Leseposition und
  Antwortauswahl. Auch Verbindungsübersicht, Sync-Kacheln, Release-Karten,
  Release- und Prüfprotokolle, Statistik und die Timeline-Komponenten für
  Merger und Engineer liegen in `commonMain`.
- Infrastrukturkarten, Verbindungslinien und Runner-Tätigkeiten einschließlich der technischen
  Fehlerdetails werden dort dargestellt. Die App übernimmt `runner_activity`
  direkt. Fehlt diese Übersicht, indiziert sie Befehle und Session-Zustände
  einmal pro Snapshot, bevor sie die Aktivitäten zählt.
- `DirectActivity.kt` wertet interaktive Zustände und die Chat-Warteschlange
  gemeinsam aus. Für eine ausstehende Entscheidung zählt die Befehls-ID des
  Chats, auch wenn der Befehl selbst erst mit der nächsten Antwort eintrifft.
  Archivierte Abschlüsse ändern den aktuellen Chatstatus nicht.
- `ComponentLogProjection.kt` ordnet lokale und serverseitige Logzeilen und
  erzeugt die anonymisierte Ausgabe. Die Ansicht in `ComponentLogScreen.kt`
  folgt neuen Einträgen nur am Listenende. Zeitzone, Speicherung und
  Dateiexport liegen beim Host.
- Der Android-Host bindet Lifecycle, native Views, Ressourcen, Berechtigungen
  und geschützte Speicherung an.
- Beim Aufteilen einer Kotlin-Datei die Android-Anbindung anders benennen als
  die gemeinsame Datei, etwa `AutomationContentAndroid.kt` und `AutomationContent.kt`.
  Sonst kann die JVM eine der beiden Klassen für Top-Level-Funktionen verdecken.
  `android/tools/test_mobile_sources.py` prüft die Dateinamen pro Paket.
- `FactoryHttp.kt` und `HttpTransport.kt` legen die gemeinsamen Regeln für Ktor fest. `AndroidHttp.kt`
  stellt den OkHttp-Client bereit. Factory-Zugangsdaten gehören ausschließlich
  an den jeweiligen Factory-Request; Update-Downloads prüfen Weiterleitungen
  separat und erhalten keine Factory-Zugangsdaten.
- Modellkatalog und Statistik werden mit `kotlinx.serialization` dekodiert.
  `StatisticsData` trennt Summen von Gruppendaten beim Einlesen der Antwort.
  Dezimalwerte bleiben Zeichenketten; fehlende Werte erscheinen als „Nicht erfasst“.
  Beim Aufklappen eines Abschnitts nutzt die App die bereits geladenen Daten.
- Bei dynamischen OpenCode-Inhalten muss die vollständige Nutzlast erhalten bleiben. Der
  Ereignisstrom setzt über `Last-Event-ID` am letzten verarbeiteten Cursor fort.

### Intent-Verlauf

Bei `intent-history-input-v1` lädt die App den Verlauf mit
`GET /v1/desktop/intents/{id}/context?complete=true`. Das Dokument enthält
Läufe, Archive, Fragen, Auftrag, Einstellungen, Eingaben und Factory-Ereignisse.
Der Skeleton bleibt bis zum Layout sichtbar. Scrollen und Laufauswahl arbeiten
auf dem veröffentlichten Inhalt. Die Liste zur Subsession-Navigation lädt
unabhängig davon. „Intent-Verlauf und Aktionen“ kann den bereits veröffentlichten
Stand derselben Revision übernehmen.

`IntentOpeningNetworkTest` misst auf einem Android-Gerät oder Emulator die
Zeit von der Kartenaktion bis zum ersten dargestellten Frame. Die Test-Factory
hält dabei die Subsession-Liste zurück und zählt historische Folgeanfragen.

## Funktionsumfang

Anmeldung mit Factory-Adresse und Zugangsschlüssel wie am Desktop. Intents und
manuelle OpenCode-Prompts unterstützen bis zu vier Bilder (zusammen 32 MiB) und
bis zu 16 Dateien (zusammen 4 MiB). Die App bietet feste Sessionwahl,
paginiertes Sessionarchiv mit Dateiexport und Antworten auf Fragen und Berechtigungsanfragen.

Das Flyout gliedert sich wie am Desktop in **Projekt** und **Factory**.
Die Projektauswahl nutzt das native Android-Dropdown. Es öffnet sich über der
Navigation, ohne sie zu verschieben.
Neben der Projektauswahl lässt sich das ausgewählte Projekt direkt pausieren
oder fortsetzen. Projekte lassen sich auch in Android anlegen, bearbeiten und löschen.
Das Projektlogo steht vor dem Projektnamen in der Auswahl. Darunter stehen Chats, Intents, Overview,
Agenten und (bei unterstütztem Server) Releases. Die Agenten-Kacheln zeigen aktive Intent-Zuweisungen und führen bei projektweiten Rollen zur aktuellen oder letzten OpenCode-Session. Ältere Sessions lassen sich dort auswählen oder nach Bestätigung dauerhaft löschen. Die neueste Session bleibt erhalten. In einem Intent zeigen Orchestrator und Integrator den fachlichen Verlauf dieses Intents statt des geteilten Chats. Dieser Verlauf bleibt bei einer Session-Löschung erhalten. Projekt-Merger,
Projekt-Engineer und Synchronisierung sind ebenfalls im Projektmenü. Der Factory-Block enthält
Infrastructure und Log. Die
Factory-Settings bleiben dem Desktop vorbehalten.

Das blaue **+** rechts neben **Chats** legt einen neuen Chat an. Das blaue **+** rechts neben **Intents** öffnet den Dialog für einen neuen Intent. Die Zähler stehen links davon.
Beim Projektwechsel öffnen sich die Chat- und Intent-Listen ohne Suchtext
auf der ersten Seite der aktiven Einträge. Innerhalb desselben Projekts
bleiben die gewählten Filter beim Aktualisieren erhalten.
**Folge-Intent erstellen** im Chat öffnet denselben Dialog mit vorausgefülltem
Auftrag des jeweiligen Vorschlags. Mehrere Vorschläge in einer oder mehreren
Antworten können in beliebiger Reihenfolge geöffnet werden. Nachdem die Factory den Intent eingereiht oder als Entwurf gespeichert
hat, fragt ein Dialog nach der Archivierung. Ohne Bestätigung bleibt der Chat offen.
Ein vorgeschlagener Intent ist optional: Bei Ablehnung oder ausdrücklichem Wunsch
erledigt der Agent auch aufwändige Arbeiten direkt im Chat.
Wie am Desktop ersetzt erst das erfolgreiche Speichern oder Einreihen den Vorschlag
durch **✓ Folge-Intent erstellt** und einen Link zum Intent. Die Zuordnung zur
Antwort bleibt geräteübergreifend und im archivierten Chat erhalten. Abbrechen
und Fehler verbrauchen den Vorschlag nicht. Interne Aktionslinks öffnen keinen Browser.

Ganz oben im Menü steht die horizontal wischbare **Verbindungsübersicht**:
Factory und alle Runner mit vier kompakten Spalten im sichtbaren Bereich.
Jede Spalte zeigt Icon, Name, Version und farbigen Sync-Status untereinander;
weitere Runner bleiben durch Wischen erreichbar. Die Runner verwenden wie am Desktop
Desktop- bzw. Cloud-Icons. Lokale Kopien stehen nicht in der mobilen Kopfleiste;
jeder Desktop zeigt dort seine eigene Kopie. Antippen der Factory öffnet die Factory-Verbindung mit Serveradresse,
Serverversion, offenen Zustellungen und, falls verfügbar, der Zugriffsrolle.
**Trennen** meldet die App ab. Die Serveradresse bleibt vorausgefüllt; lokale
Entwürfe und offene Zustellungen bleiben erhalten.
Runner öffnen ihre Details und laufenden Tätigkeiten. Im App-Block stehen die App-Einstellungen mit den
Einstellungen für den Agentenstatus und optionales ntfy.
Schlägt die Anmeldung vorübergehend fehl, wiederholt die App den Versuch im
Vordergrund automatisch. Bei abgelehntem Zugangsschlüssel stoppt sie. Der
Versuch lässt sich abbrechen; erst eine erfolgreiche Anmeldung speichert den Zugang.

Der Kopf zeigt den Titel der Ansicht und das Logo des Projekts, alternativ
sein Kürzel. Dialoge und Detailansichten haben links einen Zurück-Pfeil statt
des Hauptmenüs. Pfeil und Android-Zurück führen zur vorherigen Ansicht;
lokale Intent- und Antwortentwürfe bleiben erhalten.

- **Overview:** Zeigt ausschließlich das ausgewählte Projekt. Orchestrator, Implementer, Validierung und Warten auf Abnahme zeigen
  Status, Ticketnummer und auf Wunsch bis zu drei Zeilen aus OpenCode.
  Technisch abgeschlossene Intents bleiben bis zur Abnahme sichtbar. Die Abnahme
  ist per Häkchen auf der Kachel und in der Liste oder über das Detailmenü möglich.
  Danach ist der Intent als „Abgeschlossen“ im Archiv auffindbar.
- **Intents:** Ein Tipp auf einen Entwurf öffnet online direkt das
  vorausgefüllte Intent-Formular ohne Verlauf. Weitere Aktionen bleiben über
  **Entwurf verwalten** erreichbar. Laufende und archivierte Intents zeigen
  den Originalprompt und ihre Läufe. Für Probleme zeigt die App
  serverseitig angebotene Lösungen, Wiederholung oder die Rückkehr zum Entwurf.
  Rückfragen und Berechtigungen erscheinen direkt in der zugehörigen OpenCode-Session.
- **OpenCode:** Historische Läufe bleiben lesbar. Unterstützte Arbeitssessions
  lassen sich übernehmen und nach abgeschlossenem Prompt an Factory übergeben.
  Diskussionssitzungen lassen sich fortsetzen, abschließen oder zur Umsetzung
  freigeben. Wenn nach einem abgeschlossenen Turn die nächste Nutzereingabe ansteht,
  zeigt die Status-Pill „Diskussion: Antwort benötigt“. Der Verlauf reicht bis
  zur Promptleiste. Beim Öffnen springt er zum neuesten Eintrag und folgt neuen
  Einträgen, solange man am Ende bleibt. Beim Hochscrollen erscheint über dem
  Promptfeld „Zum aktuellsten Eintrag“. Das Promptfeld wächst bis zu fünf Zeilen
  und scrollt danach.
  Bilder und Dateien lassen sich über die Büroklammer neben „Senden“ oder
  über das Kopfmenü hinzufügen, auch bei Folgeprompts in „Warten auf Abnahme“.
  Bei nativen OpenCode-Rückfragen wählt die Büroklammer neben der Antwort Bilder
  aus. Die Factory übermittelt sie als Nachricht in derselben Session; die
  Formularantwort bleibt unverändert. Dafür muss der Runner die Funktion unterstützen.
- **Releases:** Release-Verlauf, Logs und Start mit den vom
  Runner gemeldeten Attributen stehen über die [Projekt-Release-API](project-releases.md)
  zur Verfügung. Ein Start muss bestätigt werden. Der Code läuft auf dem Runner,
  nicht auf dem Android-Gerät. Ein blaues, drehendes Zahnrad markiert ein
  laufendes Release des ausgewählten Projekts im Menü.
- **Projekt-Merger und Projekt-Engineer:** Beide Ansichten verbinden OpenCode
  und Factory-Schritte chronologisch. Validierungen, vom Engineer beauftragte
  Releases und Läufe der Projektskripte aus OpenCode stehen als eigene Zeilen
  im Verlauf; die Ausgabe öffnet sich in einem Logdialog. Übergaben nennen die
  beteiligten Rollen und den Grund. In der Synchronisierung öffnet „Prüfprotokoll
  öffnen“ den jüngsten Lauf der angezeigten Integration. Bei einem Ladefehler
  bleiben die letzten Daten sichtbar, während die App erneut abruft.
  Merger-Prompts bleiben lokal als Entwurf erhalten und werden über die
  verschlüsselte Zustellung eingereiht.
- **Infrastructure:** Factory-Server, Clients und Runner stehen in einer
  vertikalen Liste mit Adressen, Versionen, Status und verfügbaren Betriebsdaten.
  Das rechte Drittel zeigt die Verbindungen zum Server; Rundbögen markieren
  Kreuzungen ohne Verbindung. Bekannte Daten bleiben auch offline sichtbar.
- **Log:** Wie am Desktop stehen die neuesten Einträge oben. Die Auswahl zeigt
  alle Komponenten, Meldungen der Android-GUI, Factory-Ereignisse oder die
  Ereignisse eines einzelnen Runners. Neue Einträge werden bei geöffneter Ansicht
  automatisch geladen; ältere können separat nachgeladen werden. Bei einer
  unterbrochenen Verbindung bleiben bereits geladene Einträge sichtbar.

Ein bereits gültiger Zugangsschlüssel funktioniert auch auf Android. Für einen
separat widerrufbaren Zugang empfiehlt sich ein eigener
[Operator-Schlüssel](deployment.md#zugangsschlüssel-und-rollen).

## Systemdialog-Abnahme im Emulator

`scripts/smoke-android-device.py --serial emulator-5580` prueft mit dem
installierten APK und einem isolierten echten Rust-Server Anmeldung, Bildauswahl
ueber DocumentsUI, unveraenderten Bild-Upload sowie SAF-Dateiexport mit
bytegenauem Vergleich. Die Abnahme setzt die App-Daten auf dem ausdruecklich
ausgewaehlten Emulator zurueck; nicht fuer ein persoenliches Geraet verwenden.
Bild- und Exportpfad sind bestanden. Dies ersetzt keine reale Geraete-/Doze-Abnahme.

Mit `--upgrade-to 0.1.2` wird zusaetzlich der eingebaute GitHub-Updater aus einer
aelteren installierten Version gestartet. Der Test erlaubt die angebotene
Play-Protect-Pruefung, wartet auf die tatsaechlich installierte neuere Version
und prueft anschliessend den Zugriff mit der erhaltenen Factory-Anmeldung.
Diese Upgrade-Abnahme von `0.1.2-dev` auf das veroeffentlichte `0.1.2` ist
bestanden, einschliesslich Play-Protect-Pruefung und Android-Installer.
Beleg fuer Bildimport, SAF-Export und Upgrade:
`/tmp/opencode/yf-android-device-tb7yossq`.

Zugangsdaten und der einzelne ausstehende Schreibauftrag werden mit einem
Android-Keystore-Schluessel AES-GCM-verschluesselt gespeichert. Ein unsicherer
Schreibauftrag behält Factory-Adresse, Payload und Request-ID auch beim Neustart.
HTTPS ist erforderlich; HTTP ist ausschließlich fuer localhost/127.0.0.1 und
den Emulator-Host 10.0.2.2 freigegeben. Keine Zugangsdaten in URLs.

## Bauen und pruefen

JDK 17, Android SDK Platform 36 und Build Tools 36.0.0 bereitstellen:

```sh
cd android
./gradlew :app:assembleDebug :app:lintDebug
./gradlew :app:connectedDebugAndroidTest
```

Debug-APK: `android/app/build/outputs/apk/debug/app-debug.apk`. CI baut und
prüft dieses APK mit Lint und lädt es als `yoloforge-android-development` hoch.
Für lokal signierte Release-Builds siehe unten.
Gradle Wrapper 9.6.1 ist mit Distributions-SHA256 gepinnt.
Das Android Gradle Plugin ist auf 9.5.3 gepinnt. Java-Compiler- und
Lint-Warnungen brechen den Build ab; Gradle lässt sich zusätzlich mit
`--warning-mode fail` prüfen. Reine Versions-Empfehlungen sind vom Lint-Gate
ausgenommen, damit Netzwerk-Metadaten einen unveränderten Build nicht verändern.
Das Ziel bleibt bewusst API 36: API 37 erfordert einen zusätzlichen
Nutzerfreigabe-Ablauf für lokale Factory-Verbindungen.
Der Android-Preflight konfiguriert zusätzlich den signierten Release-Zweig mit
einem nicht vorhandenen Test-Keystore-Pfad. So werden DSL-/Gradle-Warnungen
auch in der Signierung geprüft, ohne Signierschlüssel zu lesen oder anzulegen.

Lokal bestanden: Build, Lint und Instrumentierungstests im isolierten
Android-17-Emulator: Keystore/Endpoint-Regeln, identischer Replay nach verlorener
HTTP-Antwort, Verhinderung eines Factory-Wechsels fuer ausstehende Aufträge sowie
Wiederherstellung eines abgelehnten Prompts als verschluesselter Entwurf.
Zusaetzlich bestanden: echte Android-UI gegen einen isolierten Rust-Server:
Anmeldung mit Zugangsschlüssel, Fragenbenachrichtigung, Formularantwort, Promptanlage und Erhalt einer
festen Sessionwahl beim Speichern/Wiedereroeffnen sowie nach Activity-Neustart,
Archivnavigation und Anhangangebot. Weitere Vertragstests pruefen Binärintegrität,
bedingte Mehrfachauswahl, Integer-Typen und Update-Transportregeln. Ausfuehren mit
`python3 scripts/smoke-android.py --serial EMULATOR_SERIAL` nach dem APK-/Test-APK-
Build; nur einen dedizierten Testemulator verwenden (App-Testdaten werden benutzt).
`--sign-in-only` prüft die Anmeldung mit gültigem und ungültigem Schlüssel ohne
Runner- oder Archiv-Testdaten.
`--project-management` prüft das native Projekt-Dropdown sowie Pausieren
und Fortsetzen.
`--parity` prüft die Release-Übersicht, das verlaufsfreie Bearbeiten eines
Entwurfs, die Wiederherstellung lokaler Änderungen und den kompakten Löschdialog.
Für die Größenprüfung den Test einmal in einem schmalen und einmal in einem
breiten Emulatorfenster ausführen. Er startet kein Release.

`--remaining-parity` prüft die echte 60-Sekunden-Entwurfssperre und den
bestätigten Release-Start gegen einen isolierten Factory-Server. Nur eine
HTTP-Runner-Fixture nimmt den Release-Auftrag entgegen; sie meldet ein
synthetisches Ergebnis zurück und führt kein Skript aus. Vorher-/Nachher-Snapshots
und der empfangene Auftrag werden ohne Zugangsdaten im ausgegebenen
Evidenzverzeichnis abgelegt. Mit `-PisolatedAndroidSmoke` beim Debug-Build
bekommen App und Testpaket eine separate Kennung, damit keine vorhandene
App-Installation ersetzt werden muss.

Der vollständige Abgleich der Desktop-Änderungen steht in
[android-desktop-parity.md](android-desktop-parity.md).
Der Test startet keinen Runner und fuehrt keine Modellaufrufe aus.
Instrumentierung und API/UI-Test werden lokal im Emulator ausgeführt.

Promptentwuerfe inklusive Bildern und fester Sessionwahl werden beim Verlassen
des Editors bzw. beim Hintergrundwechsel im verschluesselten Vault gespeichert,
getrennt je Factory und Projekt. Nach einer endgueltigen HTTP-Ablehnung wird der
Prompt wieder als Entwurf bereitgestellt. Nicht mehr aufgelistete feste Sessions
werden im Entwurf bewahrt und nicht automatisch umgebunden.
Nach Rotation/Activity-Neustart werden Projekt und geoeffneter Prompteditor
wiederhergestellt. Der Bundle enthaelt nur Navigation; Prompt/Bilder bleiben im
verschluesselten Vault. Antwortentwuerfe sind nach Factory, Frage und Revision
getrennt und werden beim Wiedereroeffnen oder nach Rotation geladen.

Formulare unterstuetzen beschriftete Auswahl mit Beschreibungen, Mehrfachauswahl,
eigene Werte, Boolean, Integer, Number sowie `eq`/`neq`-Bedingungen und versteckte
Felder. Inaktive Felder werden nicht gesendet. Pflichtfelder, Laengen, Wertebereiche
und Auswahlanzahl werden lokal geprueft; die API bleibt massgeblich. Externe
Anmeldefelder werden weiterhin in OpenCode beantwortet.

Der Archivbrowser haelt die Revision beim Blaettern fest. Lokale/inline
Binaersnapshots werden vor dem Export mit SHA256 geprueft; der Android-Dateidialog
bestimmt das Ausgabeziel. Fremde Dateinamen werden nicht als Pfade verwendet.
Ein ausstehender Dateiexport wird verschluesselt gespeichert und uebersteht Rotation.

## Benachrichtigungen und Grenzen

Die Android-App ist bei einer Factory gleichzeitig angemeldet. Der optionale
Agentenstatus nutzt eine laufende Factory-Verbindung und meldet bei Netzverlust
eine unbekannte statt einer veralteten Anzahl. Android begrenzt die Laufzeit
dieses `dataSync`-Foreground-Service. Für allgemeine Rückfragenhinweise bleibt
die optionale [ntfy-Begleitapp](background-push.md) verfügbar.

## APK-Updates

`App-Updates` prueft das neueste stabile GitHub-Release. Nach Auswahl werden
APK und SHA256-Datei nur von den vorgesehenen GitHub-Hosts geladen. Pruefsumme,
Paketname, hoehere Version sowie der gepinnte Release-Schluessel und die Signatur
der installierten App muessen passen. Erst dann startet die Android-Systeminstallation;
ihre Berechtigung und Bestaetigung bleiben beim Nutzer. Kein stilles Installieren.
Factory-Zugangsdaten werden niemals an GitHub weitergegeben. Debug-Installationen
koennen nicht mit dem anders signierten Release-APK aktualisiert werden.
Die reale Updateinstallation wartet auf ein neueres veroeffentlichtes Android-Asset.
Lokal zusaetzlich geprueft: Installation des stabil signierten Release-APK,
erneute Installation mit demselben Schluessel und Aufruf des Fragen-Deep-Links
bis zur Anmeldung im dedizierten Emulator.

## Lokale Kopien entfernen

Lokale Kopien in der Synchronisierungsansicht öffnen per Antippen einen Dialog.
„Entfernen“ entfernt ausschließlich die Registrierung im gewählten Projekt;
Dateien auf dem anderen Gerät bleiben unverändert. Eine noch aktive Desktop-GUI
kann ihre Kopie erneut registrieren. Die Aktion benötigt eine Factory mit
`project-sync-remove-target-v1`; ältere Server zeigen die Details ohne verfügbare
Entfernen-Aktion.

## Stabile Release-Signierung

Auf ausdrücklichen Wunsch wurde ein dauerhafter RSA-4096-Release-Schlüssel lokal
angelegt: `$XDG_DATA_HOME/yoloforge/signing/android`, standardmäßig
`~/.local/share/yoloforge/signing/android`. Das private Verzeichnis enthält
`release.p12`, Passwortdatei, `signing.json` und Sicherungshinweise. Für spätere
App-Updates muss dieses gesamte Verzeichnis erhalten und sicher gesichert werden.
Private Schlüssel und Kennwörter gehören nicht ins Repository; dort liegt nur
der öffentliche Zertifikatsfingerprint in `android/release-certificate.sha256`.

```sh
python3 scripts/android-release.py
```

Alternativ liest der Helfer die vorhandene Identität aus
`YOLOFORGE_ANDROID_KEYSTORE` (absoluter Pfad), `YOLOFORGE_ANDROID_KEY_ALIAS`
und `YOLOFORGE_ANDROID_STORE_PASSWORD`; `YOLOFORGE_ANDROID_KEY_PASSWORD`
ist optional und verwendet sonst das Store-Passwort. Eine teilweise gesetzte
Umgebung wird abgelehnt, nicht still durch einen anderen Schlüssel ersetzt.
`--signing-dir PFAD` hat Vorrang und erhält den bisherigen CI-Vertrag.
`--check-signing` prüft ausschließlich Lesbarkeit und Vollständigkeit der
Eingaben, ohne Build, Signierung oder Schlüsselanlage. Die Prüfung ersetzt
nicht die anschließende APK-/AAB-Zertifikatsprüfung.

Factory prüft diese Eingaben für jedes Release-Ziel vor Versionscommit und
Tag, auch bei `RESUME_TAG`. Der ausführende Runner benötigt die bestehende
Signieridentität; das Play-Servicekonto ist kein Android-Signierschlüssel.
Fehlt die Identität, stoppt das Skript mit einer konkreten Fehlermeldung,
ohne automatisch einen Ersatzschlüssel anzulegen.

Das Factory-Release-Manifest fordert außerdem die Secrets
`ANDROID_KEYSTORE_BASE64`, `ANDROID_STORE_PASSWORD` und `ANDROID_KEY_ALIAS`
an – dieselben Werte wie im GitHub-Release-Workflow. Diese müssen in Factory
unter „Values and Secrets“ hinterlegt und für den Release-Workflow freigegeben
sein. GitHub erlaubt keinen Export bereits gespeicherter Secret-Werte;
verwende die ursprüngliche Signieridentität, keinen neu erzeugten Schlüssel.
Das Play-Servicekonto (`ANDROID_PLAY_PUBLISHING`) bleibt ein separates Secret.
Der Factory-Importer akzeptiert Base64 mit ASCII-Leerraum, insbesondere
Zeilenumbrüche üblicher Base64-Werkzeuge und CRLF. Alphabet und Padding werden
weiterhin strikt geprüft; Anführungszeichen, ungültige Zeichen und leere
dekodierte Daten werden abgelehnt.
Factory materialisiert die Signierdateien ausschließlich im privaten temporären
Release-Verzeichnis und entfernt sie bei Erfolg oder Abbruch. Rohe Signing-Secrets
werden nicht an Build-, Download- oder Deployment-Prozesse weitergereicht.
`YOLOFORGE_ANDROID_SIGNING_DIR` verbindet den temporären Speicherort mit dem
archivierten Android-Build; ein explizites `--signing-dir` hat weiterhin Vorrang.
Die Zertifikatsprüfung gegen `android/release-certificate.sha256` bleibt zwingend.
Ein alter Release-Tag enthält weiterhin seine alten Skripte; `RESUME_TAG=v0.2.94`
übernimmt diese Änderung nicht. Für die korrigierte Fassung ein neues Release
vom integrierten Commit starten.

Der Helfer baut mit JDK 17, führt Release-Lint aus und prüft beide Signaturen
gegen den gepinnten Fingerprint. Ausgabe: `dist/yoloforge-android-vVERSION.aab`
für die Google Play Console und `dist/yoloforge-android-vVERSION.apk` für die
direkte Installation, jeweils mit SHA-256-Datei. Version und
Android-VersionCode werden aus der Cargo-Workspace-Version abgeleitet.
Vorhandene abweichende Ausgabeartefakte werden nicht überschrieben.
`--init-signing` ist nur für die einmalige Einrichtung eines bislang nicht
vorhandenen Schlüsselverzeichnisses gedacht; es ersetzt niemals einen Schlüssel.
Der Release-Workflow benötigt `ANDROID_KEYSTORE_BASE64`, `ANDROID_STORE_PASSWORD`
und `ANDROID_KEY_ALIAS` (PKCS12, gleicher Key-/Store-Passwortwert). Ein
Signierfehler blockiert die Veröffentlichung. Die Play Console muss das
Zertifikat dieses Schlüssels als Upload-Zertifikat akzeptieren. Bei einer
bestehenden Play-App muss außerdem der `versionCode` höher als der zuletzt
hochgeladene sein.
