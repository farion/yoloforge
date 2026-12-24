# YOLO-720: Antwort-Schreibpfad und UTF-8

## Produktionsdaten

Die vom Auftrag bereitgestellten, lesend erhobenen Daten sind unverändert als
Testfall in `shared/question-answer-utf8.json` abgelegt:

- Frage `abbd26ad-601f-41ab-b953-f12eef8e097b`, Revision 3.
- Option `label` und `value`: `Standardlizenz bestätigen`.
- Gespeicherte `answer.q0`: `Standardlizenz bestÃ¤tigen`.
- `answer_request`: `69768990-60e4-493f-9738-8ccd327b8433`.
- `orchestration_note`: `automation pending`.

Die zusätzliche Produktionsabfrage ergab keine `question_evaluations`-Zeile für
diese Frage. Der Request existiert mit `rowid=19812`, `history_kind=Question`.
Die historischen Requests und Events speichern weder das HTTP-Absendergerät
noch den ursprünglichen HTTP-Body. Damit lässt sich der damalige Client aus
diesen Daten nicht rekonstruieren. `automation pending` wird schon beim
Anlegen einer geeigneten Frage gesetzt und bezeichnet keine ausgeführte Antwort.

## Geprüfter aktueller Schreibpfad

1. Desktop: `QuestionAnswer::payload` und `send` in
   `crates/factory-gui/src/dialogs.rs` übernehmen den Optionswert in den Outbox-Body.
   `FactoryClient::management_request_detailed` serialisiert ihn mit Reqwest
   `.json(body)`. Die CLI nutzt `FactoryClient::answer_question` ebenfalls mit
   `.json(body)`.
2. Android: `ApiHttp.exchange` in
   `android/app/src/main/kotlin/dev/yoloforge/mobile/ApiHttp.kt` liest und schreibt
   ausdrücklich UTF-8. `Outbox.wireBody`/`requestBody` verändern den Antwortwert
   für `/v1/questions/{id}/answer` nicht.
3. Eingang: `work_routes::answer_question` verwendet Axums
   `Json<AnswerQuestionWithImages>`-Extractor. Rohe Latin-1-Bytes sind kein
   gültiger UTF-8-JSON-Body und werden abgelehnt. Bereits beschädigter Text kann
   dagegen gültiges UTF-8 sein und wird unverändert angenommen.
4. `Store::answer_question_with_images`/`answer_question` reichen `answer` an
   `queue_answer`. Dessen `record_queued_answer` übernimmt den JSON-Wert
   unverändert und setzt Request-ID und Zustand vor dem Speichern.
5. `structured_storage::save_question` und `question_answers::parse` bilden
   Textfelder auf `NativeFormValue::Text` ab. `question_answers::save` schreibt
   deren UTF-8-Bytes über Hex/`decode(...,'hex')`; `load` verwendet
   `String::from_utf8`. Es gibt dort keine Latin-1-Umwandlung.
6. Die aktuelle interne Automation prüft Optionswerte auf exakte Gleichheit.
   `valid_answer` lehnt den beschädigten Wert dieses Originaldatensatzes ab.
   Der FAQ-Automatismus verwendet diese Frage wegen `custom: true` nicht.
   Diese Codebefunde ersetzen keine historische Absenderaufzeichnung.

Die Tests verfolgen unveränderte UTF-8-Strings durch diese Grenzen. Sie bilden
keinen Datenbanklauf nach und starten keine Factory oder Benutzer-GUI.
Insbesondere stellt ein testlokal angenommener Latin-1-Decoder keinen Beleg dar,
dass der damalige Absender Windows PowerShell war.

## Änderung und Abgrenzung

Die zentrale JSON-Response-Kennzeichnung `application/json; charset=utf-8`
bleibt als getestete Interoperabilitätskorrektur für Legacy-HTTP-Textdecoder
erhalten. Rust- und Android-JSON-Clients erhalten den korrekten Optionswert auch
mit dem bisherigen Header `application/json`; das sichern Tests mit dem
Originaldatensatz über ihre tatsächlichen HTTP-Implementierungen ab.

Der Schreibschritt vor der Speicherung ist jetzt separat datenbankfrei getestet.
Intakter Optionswert und bereits beschädigter Originalwert bleiben dabei jeweils
unverändert. Letzterer darf nicht pauschal ersetzt oder verworfen werden:
Das Originalformular erlaubt ausdrücklich eigene Texte (`custom: true`).
Die historische gespeicherte Antwort wurde nicht geändert.

## Prüfungen dieses Nacharbeitslaufs

- Sechs neue Rust-Tests: HTTP-Eingang, Rust-Clients, Desktop-Outbox,
  Automation, Schreibschritt und typisierte Speicherwerte.
- Ein Android-JVM-Test mit `Api`, `ApiHttp` und `Outbox`, jeweils mit und ohne
  explizite Charset-Angabe; keine Instrumentierung oder App gestartet.
- Der erste Android-Aufruf fand wegen des isolierten `HOME` kein SDK. Mit dem
  vorhandenen SDK unter `/home/frre/Android/Sdk` bestand der Test:
  `ANDROID_HOME=/home/frre/Android/Sdk ./gradlew --no-daemon :app:testDebugUnitTest --tests dev.yoloforge.mobile.ApiQuestionEncodingTest`.
- Die früher bestandenen Overview- und Charset-Kompatibilitätstests wurden
  nicht erneut ausgeführt.
