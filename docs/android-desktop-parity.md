# Android-Abgleich: Desktop v0.1.34 → `6849cc0`

**Review-Evidenz:** [vollständiger Android-Implementierungsdiff](review/android-parity/implementation.diff)
(Arbeitsstand gegen `6849cc0`, inklusive neuer Dateien und des Smoke-Harness),
[Desktop-Dateiumfang](review/android-parity/desktop-scope.tsv),
[Snapshot-Diff](review/android-parity/snapshot.diff) und
[vollständiger abgefangener Release-Job](review/android-parity/captured-job.json).
Der Implementierungsdiff zeigt die Codeänderungen; Snapshot und Job sind die
getrennten Laufzeitbelege. Alle sind Teil des Review-Arbeitsstands, nicht bloß
Verweise auf temporäre Build-Artefakte.

Basis: `0a900ff..6849cc0` (Netto-Diff). Die Tabelle gruppiert Wiederholungen und
Merge-Auflösungen nach Verhalten. **Mobil** bezeichnet eine native Umsetzung;
**gemeinsam** bedeutet server-/runnerseitiges Verhalten, das nicht auf das
Telefon dupliziert wird. **Teilweise** kennzeichnet ausdrücklich keine volle
Funktions- oder Darstellungsparität. Java-Dateien unten liegen unter
`android/app/src/main/java/dev/yoloforge/mobile/`.

| Desktop-Änderung / Referenz | Android-Umsetzung oder Abgrenzung |
| --- | --- |
| Vier Overview-Phasen, Einreihung und Validierung `0a4c317`, `cff948a`, `d1ad2c7`, `a2a9d9d`, `20d5739`, `c993587`, `9a77b4d` | **Mobil:** `IntentFlow.lane`, `bucket`, `status`, `MainActivity.overview`: Orchestrator, Implementer, Validierung, Erledigt; wartende Sessions/Runner und Reviewer/Merger bleiben unterscheidbar; Entwürfe sind keine laufende Arbeit. |
| Overview-Aufmerksamkeitsstatus `31808c3`, `879bc5c`; Sessions-Zähler `f2807cf` | **Mobil:** `MainActivity` berechnet Badges aus den Projektionen von `IntentFlow`; offene Fragen und wartende bzw. erledigte Arbeit haben getrennte Symbole. |
| Ticketnummern, gleich breite Kacheln und links ausgerichtete Pills `3b56e26`, `8b49877`, `5eb5bad`, `6849cc0` | **Mobil:** `overviewCard` nutzt die volle Breite und die Serverreferenz, mit Status in einer eigenen Zeile. Tooltip beginnt mit der Ticketnummer; Long Press statt Desktop-Hover. Desktop-Verbindungsbögen zwischen Spalten entfallen zugunsten vertikaler Phasen bei begrenzter Breite. |
| Optionale OpenCode-Vorschau `9e6a160`, `7d233f1`, `a155d85`, `af29221` | **Mobil:** `overviewCard` lädt bei aktivierter Vorschau bis zu drei Textzeilen; `OpenCodeTranscript.preview` filtert aus Archivtext. **Teilweise:** kein separater Desktop-Hover-Log mit fünf Zeilen. |
| Einheitliche Intent-Ansicht aus Liste und Overview; dreizeilige Liste, Seitenliste und Laufwahl `32b4789`, `c2a5f63`, `6bd6b78`, `1247948` | **Mobil:** `project`, `intentDetails`, `sessionRunPicker`; Vollbreitenzeilen und native Laufwahl statt nebeneinanderliegender Desktop-Panes. |
| Ursprüngliche Implementer-Session nach Veröffentlichung; alte Läufe, Titel und read-only `afba838`, `66a05cf`, `760e504`, `77814e1` | **Mobil:** `IntentFlow.publicationSource/currentRun`, `sessionTitle`, `readConversation`; der neueste Lauf kann ältere Turns nachladen; ein historisch gewählter Lauf bleibt einzeln lesbar. |
| Intent-Historie, Wiederholen, Rückkehr zum Entwurf, Retry- und Veröffentlichungshinweise `e6cda58`, `f3c46f2`, `75499ec`, `77814e1` | **Mobil:** `intentDetails`, Inbox-`problem`, `canReturnToDraft`; Sessionwahl schließt unzulässige oder veröffentlichte Worktrees aus. **Gemeinsam:** serverseitige Retry-Arbitration und Worktree-/Merge-Recovery. **Teilweise:** nicht alle Desktop-Merge-Hinweise haben ein eigenes Android-Widget. |
| Manuelle Übernahme, Übergabe, Inline-Fragen `563b11c`; orchestrierte Diskussion `8ce3db1`; Einreihen von Diskussionsturns `ce3632b`, `ff69b6a` | **Mobil:** `sessionActions`, `sessionComposer`, `inlineQuestion`, `discussion`, `Outbox`; ererbte Session-Konfiguration bei Folgeprompts, lokale verschlüsselte Entwürfe und vorläufige Nachrichten, die bei Archivierung ersetzt werden. **Gemeinsam:** Server entscheidet über Übergabe, Review, geparkte Prompts und read-only Diskussion. **Teilweise:** Android öffnet den manuellen Composer nur bei freier Session; serverseitiges Einreihen während eines aktiven Turns bedeutet nicht, dass Android denselben Eingabepunkt anbietet. |
| Direct-Start über Runner mit Modell und optionalen MCPs; halbautomatische Session-Verwaltung `563b11c`, `49d01d3` | **Mobil:** `directSession`, `renderDirectOptions`, `DirectOptions`; nur gebundene, erreichbare, kompatible Runner, verbundene Modellzugänge und Projektfreigaben. Erforderliche MCPs sind sichtbar und fix; unveränderte Auswahl erbt die Projektkonfiguration, Abwählen aller optionalen MCPs sendet `[]`. Die Auswahl gilt nur für den ersten Prompt. |
| Vollfenster-Overlay und Draft ohne Verlauf `c21aeac`, `9389d92`, `c92f387`; Entwurfssperre, Konflikt und Session-Auswahl `9cc604c` | **Mobil:** `beginDraftEdit`, `compose`, `draftConflict`, `retry`; kein Verlauf im Editor. **Gemeinsam:** Sperrlaufzeit, Revisionsprüfung und Ablehnung fremder Sperren in `crates/factoryd/src/store/tasks.rs`. Android sendet den Edit-Token und bewahrt lokale Entwürfe. |
| Nativer OpenCode-Dialog, Tabwechsel ohne Duplikat, ausblendbare Seitenleiste `d6bbf2a`, `0343b6e`, `49d01d3` | **Nicht anwendbar:** kein SDL-/egui-Fenster und keine Desktop-Tabverwaltung. In Android öffnet die gewählte Session eine native Ansicht; Zurück und Laufwahl ersetzen Moduswechsel und Seitenleiste. |
| Vertikaler Verlauf, Prompt-Rand und Schlussleerzeile `1ab05f6`, `f0949f5`, `b0c37d0` | **Mobil:** `OpenCodeTranscript`, `sessionComposer`: umbrechender Monospace-Text, volle Breite und markierte Nutzereingaben. **Nicht anwendbar:** egui-Geometrie und Pfeiltasten zur Wiederbelegung des Prompts (Android nutzt explizites Tippen/Senden; der Verlauf bleibt lesbar). |
| Toolgruppen, Shell-Ausgabe und Archivzugang `77814e1`, `1630f8a`, `9cc604c` | **Mobil:** `flushTools`, `nativeActivity`, `tool` gruppieren aneinandergrenzende Aktivität mit Zählern; Shell-Aufruf und Ausgabe bleiben gemeinsam, Aufklappen verändert keine Session. Technik/Archiv bleiben außerhalb der normalen Nachrichtenansicht. |
| Markdown-Tabellen, Code, Patch und Volltext `77814e1`, `ff69b6a`, `c791def`, `9cc604c` | **Mobil:** `prose` zeigt Tabellen als umbrechende Zeilen mit Spaltenlabels statt einer breiten Rasteransicht; `markdown` verarbeitet Backtick-/Tilde-Fences und `code` rendert Patch-Zeilennummern, Zu-/Abgangsfarben, sprachabhängige Spans und schlichten Text. Keine Gleichheit mit dem Desktop-CommonMark-/Syntaxrenderer behauptet: Android hat bewusst ein kleines Markdown- und Sprachsubset; unerkannte Inhalte bleiben als lesbarer Text sichtbar. |
| Getrennter Factory-Prompt, Modell/Dauer/Rate und Veröffentlichungsstatus `77814e1`, `c791def`, `ff69b6a` | **Mobil:** `userPrompt` trennt bekannte Factory-Anweisungen vom Originalprompt, `footer` zeigt verfügbare Antwortmetadaten. Ein archivierter Übernahmestatus wird dem Antwortfooter desselben geladenen Abschnitts hinzugefügt; Blocker oder über Seitengrenzen geladene Status bleiben als eigenständige Zeile sichtbar. **Teilweise:** keine Zusammenführung aus verschiedenen Archivseiten oder zusätzliche Ableitung aus fremden Merger-Archiven im Renderer. Intent-Status und Inbox nutzen weiterhin den gemeinsamen Snapshot. |
| Projektweite Releases `bd6b2e8`, `49d01d3` | **Mobil:** `releases`, `releaseEditor`, `releaseDetail`, `ProjectRelease`, `directSession`: Verlauf, Log, Agent, typisierte Eingaben, bestätigter Start/Abbruch und Pinning von Skript/Manifest. **Gemeinsam:** Checkout-Prüfung, Dispatch, Lease, Log und Ausführung. |
| Release-Fehler im Projektkontext `bd6b2e8` (`app.rs`: `release_failures`) | **Mobil:** `ReleaseFailureNotices` verarbeitet denselben dauerhaften Ereigniscursor. `MainActivity.probeConnection` fragt bei unterstützter API im Vordergrund auch außerhalb der Release-Ansicht nach und `refresh` verarbeitet denselben Feed ohne doppelte Meldungen. Historische Fehler werden beim ersten Snapshot nicht nachgemeldet; der Toast nennt das Projekt und verweist auf das Release-Log. Android-Systemtoast statt Desktop-Toast mit Logo; kein Hintergrund-Push für Releases. |
| Verbindungsaufbau, einmaliger Snapshot-Retry, Internetkennzeichnung `7b35726`, `563b11c`, `a9dc5c3` | **Mobil:** `MainActivity.probeConnection/loadSnapshot`, Verbindungsstatus im Hauptmenü und am Factory-Knoten; der Globus in den Verbindungsdetails kennzeichnet ein öffentliches Ziel. `FactoryRoute` klassifiziert nur nach erfolgreichem Request und ausschließlich öffentlichen DNS-Adressen ohne bekannten Proxy. Androids `HttpURLConnection` liefert keinen tatsächlichen Peer; gemischte/unbekannte Ziele bleiben neutral. Keine Android-Anzeige der von Factory beobachteten öffentlichen Client-IP in einer Desktop-Topologie. |
| Infrastrukturkanten, Client-/Runner-Netzwerk und lokale Runner-Recovery `a9dc5c3`, `9cc604c`, `d01397f` | **Mobil:** Vertikale Topologieliste mit Verbindungen rechts, Rundbögen an Kreuzungen und Kacheln für Factory, Clients und Runner. Die Kacheln zeigen u. a. Adressen, Versionen, Status und OpenCode-Zustand bzw. Protokollkompatibilität, soweit bekannt. **Nicht anwendbar:** Start/Restart eines am Desktop-GUI-Host installierten Runner-Dienstes. **Gemeinsam:** Runner-Finalisierung und serverseitige Ablehnung verschobener Sessions. |
| Log und Desktop-spezifische Präsentation (`32b4789`, `563b11c`, `9cc604c`) | **Mobil:** Native Logansicht mit Filtern für GUI, Factory und einzelne Runner sowie nativer Benachrichtigungsverlauf. Die GUI zeigt lokale Android-Diagnosen statt Meldungen des Desktop-Clients oder seiner lokalen Runner-Prozesse. **Teilweise:** Token-Pills und Übersetzungs-/Hover-Details werden nicht vollständig nachgebildet. Desktop-Regeln für SDL, Zwischenablage und Drag-and-drop sind keine Android-Fensteranforderungen; Android nutzt die System-Dateiauswahl. |
| Implementer-/Reviewer-Regeln, Decision-only-Korrektur, Rework-Obergrenze, Pinning und Promptmigration `c595ded`, `ce3632b`, `ff69b6a`, `c791def`, `1630f8a`, `e9dbe9b`, `1c3713d` | **Gemeinsam:** `factoryd`, `factory-runner`, `factory-opencode`, `factory-protocol` und `prompts/`; Android sendet den Intent und zeigt den resultierenden Zustand, steuert keine Agenten intern. |
| Versionsstempel, Docker/Compose, lokale Desktop-Deployment- und Build-Skripte, Desktop-i18n und Dokumentationsbereinigung | **Nicht anwendbar:** keine eigenständige Android-Funktion. Android liest den Versionsstand aus `Cargo.toml`; der App-Workflow ist in [android.md](android.md) beschrieben. |

### Abgrenzung weiterer Änderungen im Desktop-Netto-Diff

| Desktop-Bereich | Zuordnung im Android-Review |
| --- | --- |
| Summary/Outcome statt Status-Platzhaltern, Blocker und Wiedereinreihen (`model.rs`, `views.rs`, `conversation.rs`) | **Mobil:** `taskLabel`, `IntentFlow.sessionStatus`, `IntentFlow.problem`, `intentDetails`, Inbox und Retry-Aktionen werten denselben Ticket-/Command-/Result-Vertrag aus; Detailgründe aus der Desktop-Diagnose sind nicht alle als eigene Verlaufszeilen vorhanden. |
| Dateipfade und Archiv-Anhänge (`conversation.rs`, `factory-opencode/src/excerpt.rs`, `session-archive.md`) | **Gemeinsam:** Archivaufnahme, Auszüge, sichere Datei-API. **Mobil:** `PromptFiles` und Android-Dateiauswahl für eigene Anhänge; Android stellt Archivtexte passiv dar und lädt weder Markdown-Bilder noch lokale Pfade. **Teilweise:** kein Desktop-spezifischer eingebetteter Bild-/Dateipreview für archivierte Nachrichten. |
| Fragegruppen, Bestätigungen und Zustellunsicherheit (`dialogs.rs`, `app.rs`, `backend.rs`) | **Mobil:** Frageaktion in Inbox und Session, nativer Antworteditor, unabhängige Entwürfe und verschlüsselte idempotente `Outbox`. Sammelversand aller sichtbaren Desktop-Fragen wird nicht gespiegelt; auf Android wird die jeweils geöffnete Frage ausdrücklich beantwortet. |
| SSH Befehlskanal, Finalisierung/Recovery, Scheduler, Store-Migrationen, Release-Protokoll | **Gemeinsam:** `factory-client-core`, `factory-opencode`, `factory-protocol`, `factory-runner`, `factoryd` im Umfangsbeleg. Android spricht die Factory-HTTP-API und betreibt weder SSH-Transportsitzung noch OpenCode-Prozess, Worktree oder Release-Checkout. |
| GUI-Kataloge, Footer-Zeichnung, Menüs, native Tabs, Abstände und Geometrietests (`design.rs`, `dialogs.rs`, `persistence.rs`, `build.rs`, `locales/`, `tests.rs`) | **Nicht anwendbar:** egui-Komponenten und deren Regressionstests. Die mobile Bedienung nutzt Android-Views, semantische Beschriftungen, native Dialoge und eigene Instrumentierungstests. Englischer/deutscher Desktop-Katalog ist kein von Android importierbares Laufzeitformat. |

Die funktionalen Zeilen referenzieren die ursprünglichen Commits; mehrere
First-Parent-Merges enthalten denselben Stand (z. B. `6f96cf7` → `0343b6e`,
`8f352e9` → `bd6b2e8`, `c608757` → `af29221`). Der Umfangsbeleg wird aus dem
Netto-Diff erzeugt und erfasst auch serverseitige, Doku- und Paketdateien.

Erhebungsbefehle: `git diff --name-status 0a900ff..6849cc0`,
`git log --first-parent --oneline 0a900ff..6849cc0`,
`git log --no-merges --oneline 0a900ff..6849cc0 -- crates/factory-gui` und
`git diff 0a900ff..6849cc0 -- crates/factory-gui`.

## Review-Test reproduzieren

Mit vorhandenem `target/debug/factoryd` und einem dedizierten Emulator:

```sh
./android/gradlew -p android -PisolatedAndroidSmoke :app:assembleDebug :app:assembleDebugAndroidTest :app:lintDebug
python3 scripts/smoke-android.py --serial <emulator> --remaining-parity
adb -s <emulator> shell am instrument -w -e class dev.yoloforge.mobile.ContractTest \
  com.trigonmedia.yoloforge.smoke.test/androidx.test.runner.AndroidJUnitRunner
```

Der UI-Test prüft zuerst die Ablehnung durch einen fremden Edit-Token, dann
das unveränderte Server-Entwurfsobjekt und nach realem Fristablauf den neuen
Edit-Token plus Speichern. Für Releases prüft er vor der Bestätigung und nach
„Zurück“ eine leere Historie. Danach prüft der Harness genau einen Auftrag
mit gepinnten Hashes, ausgewähltem Runner und echten JSON-Typen (`false`, `0`,
Text) sowie das sichtbare synthetische Log. `snapshot.diff` zeigt die
bereinigte Vorher-/Nachher-Projektion (Ticket und Release-Historie); weder
das Test-Repository noch das Release-Skript existieren auf dem Runner.

### Review-Ergebnis

**Nachprüfung (API 37):** Debug-App, Test-APK und `lintDebug` erfolgreich;
`ContractTest` **14/14**. Neu geprüft: historischer/duplizierter Release-Fehler,
Cursor nach Factory-Neustart und Factory-Wechsel, sowie Tabellenumbruch,
Patchzeilen/-farben, Klartext-Fence, Factory-Prompt und Veröffentlichungsfooter
bei 220 und 900 px Testbreite. Kein echtes Release und kein erneuter Dispatch.

**Bereits ausgeführter Rust-E2E-Test (API 37, 61,345 s, 1/1):** Eine fremde
Sperre wurde abgelehnt, bis zum Ablauf blieb der Entwurf unverändert, danach
ließ er sich öffnen und speichern. Weder vor der Bestätigung noch nach
„Zurück“ entstand ein Release-Auftrag. Der bestätigte Start erzeugte exakt
einen Auftrag mit ausgewähltem Runner, fest gepinnten Skript-/Manifest-Hashes
und `PUBLISH=false` (Boolean), `COUNT=0` (Zahl) und `NOTE` (Text). Android zeigte
das synthetische Log. Der Test wurde für diese Nachprüfung nicht wiederholt.

Relevanter Auszug aus dem gemessenen Snapshot-Diff:

```diff
  commands: 0 (unverändert)
  draft: true, status: backlog (unverändert)
- prompt: Draft lock fixture; revision: 2
+ prompt: Android after lock expiry; revision: 4
- release_history: []
+ release_history: [succeeded, COUNT=0, NOTE="Android confirmation fixture", PUBLISH=false]
```

Die Originalprojektionen [vorher](review/android-parity/snapshot-before.json)
und [nachher](review/android-parity/snapshot-after.json) sowie der abgefangene
Auftrag sind oben verlinkt. `succeeded` ist die vom Test zurückgesendete
Statusmeldung, kein ausgeführtes Release.
