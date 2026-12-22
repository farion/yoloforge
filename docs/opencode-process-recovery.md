# Verwaltete OpenCode-Prozesswiederherstellung

Der Runner überwacht seinen privaten OpenCode-Prozess unabhängig von
Factory-Verbindung, Heartbeat und Session-Lanes. Nur ein bestätigtes Prozessende
berechtigt zum Ersatz. HTTP-Fehler, langsame Beobachtungen, MCP-Ausfälle und
Fehler beim Lesen der Prozessidentität lösen keinen gemeinsamen Neustart aus.
Ein laufender übernommener Prozess wird nicht erneut wiederaufgenommen.

Nach Prozessende beziehungsweise fehlgeschlagenem Start wird mit 1, 2, 4, 8,
16, 32 und höchstens 60 Sekunden Abstand erneut gestartet. Erst 120 Sekunden
stabile Laufzeit setzen diesen Abstand zurück. Fehler bleiben während des
nächsten Startversuchs in den Runner-Diagnosen sichtbar. Ein Prozessausfall
beendet weder den Runner noch die unabhängigen Ausführungslanes. Heartbeat und
Unterbrechungszustellung bleiben unabhängig aktiv.

## Ein Eigentümer für die Wiederaufnahme

Die Datenbankbeobachtung für Archivpositionen dekoriert
`Database.configured(options.database)`, nicht `Database.node`. Letzteres ist
der SDK-Standard `:memory:` und würde die zuvor von `createRoutes` konfigurierte
Dateidatenbank wieder überschreiben. Beide Laufzeiten behalten deshalb
`opencode.db` unter ihrem unveränderten privaten Datenverzeichnis; Sessions,
Ausführungs-Claims und native Credentials überleben einen Prozesswechsel.
Der Regressionstest prüft die tatsächliche Provider-Verdrahtung mit Fake-Services,
ohne eine Datenbank zu starten.

Der Host bindet zuerst den festen privaten Port. Nur dessen Eigentümer führt
OpenCodes `SessionRestart.resumeSuspendedSessions` aus. Die native Abstimmung
läuft vor der Freigabe der HTTP-Beobachtungen; die eigentlichen Turns laufen
anschließend in OpenCodes Anwendungsscope weiter. Es wird nicht auf Antworten,
Modellabschlüsse oder das Ende von Tools gewartet.

Die native dauerhafte Ausführungs-Claim entscheidet über Wiederaufnahme,
nicht die Factory-Agentenrolle. Chats, Implementer, Reviewer, Orchestratoren
und schreibgeschützte Aufgaben verwenden denselben Pfad. Verläufe, vorhandene
Toolresultate, Fragen und Freigaben bleiben nativ erhalten. Abgeschlossene
beziehungsweise nativ gestoppte Turns haben keine Claim und werden nicht erneut
gestartet. Die bestehende Factory-Kontrollverarbeitung prüft weiterhin Stopps,
Pausen und Terminierungen vor weiteren Runner-Aktionen.
Eine weiter bestehende Pause wiederholt einen fehlgeschlagenen Stopp nur bei
erneut aktiver Ausführung; ein gespeicherter Sendeversuch allein unterdrückt
die Durchsetzung der Pause nach einem Ausfall nicht. Bereits unterbrochene
Sessions werden nicht erneut unterbrochen.

`GET /factory-continuity?session=…` ist authentifiziert und rein lesend. Der
Runner nutzt die native Claim und den aktuellen Ausführungseigentümer, bevor
er einen zugestellten Turn als beendet bewerten darf. Eine erhaltene Claim ohne
aktuellen Eigentümer bedeutet native Wiederanbindung, nicht ein fehlgeschlagenes
Factory-Kommando. Offene Interaktionen behalten den Eingabestatus. Dadurch
entstehen keine neuen Factory-Kommandos oder Ersatzprompts während der nativen
Wiederaufnahme. Der alte rollenbeschränkte Factory-Fallback in `tasks.rs` bleibt
für bereits terminalisierte Legacy-Ergebnisse zuständig; er ist nicht der
Wiederherstellungspfad verwalteter Server.

OpenCode begrenzt Wiederaufnahmen dauerhaft pro Turn (in 2.4.1 zehn Versuche).
Ein ausgeschöpfter Turn endet mit dem nativen Fehler statt einer weiteren
Factory-Fortsetzung. Native Recovery koordiniert Hintergrundjobs und vorhandene
Toolresultate. Sie verspricht keine transaktionale Exactly-once-Ausführung
externer Systeme: Ein Prozessverlust zwischen externer Wirkung und gespeichertem
Resultat kann nicht nachträglich ungeschehen gemacht werden. Die Integration
sendet deshalb keine ursprünglichen Aktionen oder Prompts blind erneut.

## Abbruch bei fehlender nativer Session

Eine normale Pause hält ihre Ausführungs- und Arbeitsbereichsreservierung.
Bei einem ausdrücklich geschlossenen Intent darf eine bestätigte fehlende und
inaktive native Session dagegen keinen Ausführungsplatz dauerhaft belegen.
Der Runner übermittelt dafür `native_session_present: false` im
`SessionInterrupted`-Steuerbericht. Die Factory beendet nur diesen bereits zum
Stopp angeforderten Auftrag als unterbrochen und gibt dessen Steuerung frei.
Alte Berichte ohne dieses Feld, Lesefehler, vorhandene Sessions und
Container-Steuerungen lösen diesen Abschluss nicht aus. Vorhandene Archive und
Arbeitsstände bleiben erhalten; ein vollständiger Archivscan wird nicht erfunden.

## Diagnose und Oberflächen

Das Passwort bleibt für denselben privaten Endpunkt erhalten, damit bestehende
Live-Beobachter wiederverbinden können. Beim tatsächlichen Prozessstart werden
drei vorherige `opencode-startup.N.log`-Dateien mit jeweils höchstens 256 KiB
erhalten; Adoption rotiert sie nicht. Start, PID, Prozessende, Warteabstand und
native Wiederanbindung werden protokolliert.

Desktop und Android erhalten dieselben Runner-Diagnosen und Agentenfortschritte
über das bestehende Protokoll. Ansichten lösen keine Wiederherstellung oder
zusätzliche Live-Abfragen aus. MCPs sind kein Start- oder Wiederaufnahmekriterium.

## Datenbankfreie Tests

* `opencode_supervisor` testet Eigentümerschaft, wiederholte Ausfälle,
  Startfehler, Beobachtungsfehler und begrenzte Neustartabstände.
* `managed_opencode` prüft stabile Zugangsdaten und private begrenzte Logrotation.
* Die Agent-Reconciliation-Fixtures prüfen erhaltene Claims, parallele Rollen,
  Fragen, Verbindungsfehler und das Ausbleiben neuer Prompt-Zustellungen.
* `continuity_runtime.test.mjs` prüft die tatsächliche gepinnte native
  `SessionRestart`-Implementierung mit Fake-Services, ohne Datenbank/Server.
  `FACTORY_TEST_OPENCODE_MODULES` zeigt dafür auf die installierten gepinnten
  `node_modules`. Ohne diese Variable läuft nur der Host-Vertragstest.
