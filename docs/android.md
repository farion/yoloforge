# Android-Client

Native Java-App unter `android/`, Android 8/API 26 oder neuer. Enthalten:
Anmeldung mit Factory-Adresse und Zugangsschlüssel wie am Desktop. Intents und
manuelle OpenCode-Prompts unterstützen bis zu vier Bilder (zusammen 4 MiB) und
bis zu 16 Dateien (zusammen 4 MiB). Die App bietet feste Sessionwahl,
paginiertes Sessionarchiv mit Dateiexport und Antworten auf Fragen und Berechtigungsanfragen.

Das Flyout gliedert sich wie am Desktop in **Projekt** und **Factory**.
Die Projektauswahl nutzt das native Android-Dropdown. Es öffnet sich über der
Navigation, ohne sie zu verschieben.
Neben der Projektauswahl lässt sich das ausgewählte Projekt direkt pausieren
oder fortsetzen. Projekte lassen sich auch in Android anlegen, bearbeiten und löschen.
Unter der Auswahl stehen Projektlogo und **+ Intent**, gefolgt von Intents, Directs,
Projektaktivität und (bei unterstütztem Server) Releases. Projekt-Merger,
Projekt-Engineer und Synchronisierung sind ebenfalls im Projektmenü. Die Inbox
öffnet projektübergreifend über den Kopf der App. Der Factory-Block enthält
Overview, den Benachrichtigungsverlauf, Infrastructure und Log. Die
Factory-Settings bleiben dem Desktop vorbehalten.

Im App-Block stehen die App-Einstellungen mit den lokalen Android-Push-
Einstellungen. Der letzte Menüpunkt zeigt **Verbunden**, **Verbinde...** oder
**Nicht verbunden**. Antippen öffnet die Factory-Verbindung mit Serveradresse,
Serverversion, offenen Zustellungen und, falls verfügbar, der Zugriffsrolle.
**Trennen** meldet die App ab. Die Serveradresse bleibt vorausgefüllt; lokale
Entwürfe und offene Zustellungen bleiben erhalten.
Schlägt die Anmeldung vorübergehend fehl, wiederholt die App den Versuch im
Vordergrund automatisch. Bei abgelehntem Zugangsschlüssel stoppt sie. Der
Versuch lässt sich abbrechen; erst eine erfolgreiche Anmeldung speichert den Zugang.

Der Kopf zeigt den Titel der Ansicht und das Logo des Projekts, alternativ
sein Kürzel. Dialoge und Detailansichten haben links einen Zurück-Pfeil statt
des Hauptmenüs. Pfeil und Android-Zurück führen zur vorherigen Ansicht;
lokale Intent- und Antwortentwürfe bleiben erhalten.

- **Overview:** Orchestrator, Implementer, Validierung und Warten auf Abnahme zeigen
  Status, Ticketnummer und auf Wunsch bis zu drei Zeilen aus OpenCode.
  Technisch abgeschlossene Intents bleiben bis zur Abnahme sichtbar. Die Abnahme
  ist per Häkchen auf der Kachel und in der Liste oder über das Detailmenü möglich.
  Danach ist der Intent als „Abgeschlossen“ im Archiv auffindbar.
- **Intents und Inbox:** Ein Tipp auf einen Entwurf öffnet online direkt das
  vorausgefüllte Intent-Formular ohne Verlauf. Weitere Aktionen bleiben über
  **Entwurf verwalten** erreichbar. Laufende und archivierte Intents zeigen
  den Originalprompt und ihre Läufe. Für Probleme zeigt die App
  serverseitig angebotene Lösungen, Wiederholung oder die Rückkehr zum Entwurf.
  Eine Diskussion hat ab der ersten OpenCode-Rückfrage einen Inbox-Eintrag.
  Er ist nur bei benötigter Eingabe offen und öffnet direkt die OpenCode-Session.
- **OpenCode:** Historische Läufe bleiben lesbar. Unterstützte Arbeitssessions
  lassen sich übernehmen und nach abgeschlossenem Prompt an Factory übergeben.
  Diskussionssitzungen lassen sich fortsetzen, abschließen oder zur Umsetzung
  freigeben. Wenn nach einem abgeschlossenen Turn die nächste Nutzereingabe ansteht,
  zeigt die Status-Pill „Diskussion: Antwort benötigt“. Der Verlauf reicht bis
  zur Promptleiste. Beim Öffnen springt er zum neuesten Eintrag und folgt neuen
  Einträgen, solange man am Ende bleibt. Beim Hochscrollen erscheint über dem
  Promptfeld „Zum aktuellsten Eintrag“. Das Promptfeld wächst bis zu fünf Zeilen
  und scrollt danach.
  Der Sendepfeil sitzt rechts am Feld, die Anhangsauswahl im Kopfmenü.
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
Gradle Wrapper 9.4.1 ist mit Distributions-SHA256 gepinnt.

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

Die Android-App ist bei einer Factory gleichzeitig angemeldet. Die Inbox ist
über das Flyout erreichbar; Antippen einer Meldung öffnet die Rückfrage,
Berechtigungsanfrage oder das Problem direkt. Wegwischen bearbeitet den
Inbox-Eintrag nicht. Automatisch bearbeitete Rückfragen, Starts und erfolgreiche
Abschlüsse lösen keine Android-Push-Meldung aus.

**Google-Push ohne Zusatz-App einrichten:**

1. In der [Firebase-Konsole](https://console.firebase.google.com/) ein Projekt
   erstellen und darin eine Android-App mit Paketname `com.trigonmedia.yoloforge`
   registrieren. `google-services.json` unter **Projekteinstellungen → Meine Apps**
   bei dieser Android-App herunterladen. Die Datei ist nicht der private
   Dienstkontoschlüssel und kann daraus nicht erzeugt werden.
2. Die Firebase Cloud Messaging API (HTTP v1) aktivieren. Ein Dienstkonto im
   selben Projekt mit Sendeberechtigung (`cloudmessaging.messages.create`,
   z. B. über `roles/firebasecloudmessaging.admin`) einrichten und einen
   Schlüssel im JSON-Format erstellen.
3. Am Desktop als Factory-Admin **Factory-Einstellungen → Android-Push**
   öffnen. Beide JSON-Dateien auswählen oder ihren Inhalt einfügen, den Anzeigenamen der
   Factory festlegen, aktivieren und **Speichern**. Zum Ersetzen des Schlüssels
   nur die neue Dienstkonto-JSON einfügen; leere Felder behalten ihren Wert.
4. Auf einem Android-Gerät mit Google Play-Diensten anmelden und im Flyout
   unter **Benachrichtigungen** den Inbox-Empfang einschalten. Kein Google-Login
   in YoloForge und keine eigene APK pro Factory nötig.

Der private Schlüssel wird nicht an Android ausgeliefert und nicht in der
Desktop-Anfragehistorie abgelegt. Er liegt in der Datei
`<datenbank>.android-push.json` neben der Datenbank (unter Unix mit
Benutzerzugriff, Standardrechte `0600`). Die Datei und Backups privat halten;
den Schlüssel bei einer Rotation auch in Google Cloud widerrufen. Die App lädt
nur die öffentliche Firebase-Konfiguration. Google erhält die Geräteadresse,
den Factory-Anzeigenamen und undurchsichtige IDs, aber keine Prompts,
Fragetexte, Factory-Adresse oder Factory-Zugangsschlüssel. Die eigentlichen
Inbox-Daten lädt YoloForge nach dem Öffnen direkt von der Factory.

Ohne FCM bietet die App weiterhin den direkten Empfang von Rückfragen per
Liveverbindung; für ältere Setups bleibt die optionale [ntfy-Begleitapp](background-push.md).
Der separate, optionale Agentenstatus nutzt eine laufende Factory-Verbindung
und meldet bei Netzverlust eine unbekannte statt einer veralteten Anzahl.
Android begrenzt die Laufzeit dieses `dataSync`-Foreground-Service. Google-Push
ist kein Ersatz für die Inbox; Zustellung nach erzwungenem App-Stopp oder ohne
Google Play-Dienste ist nicht zugesichert.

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
