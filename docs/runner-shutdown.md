# Geordneter Runner-Shutdown

## Behobener Lebenszyklusfehler

Im geprüften Stand 0.2.124 konnte ein Verarbeitungsschritt seine Maintenance-
und Interrupt-Arbeiten abbrechen, ohne deren Abschluss abzuwarten. Diese laufen
auf Blocking-Threads mit `Handle::block_on`; Tokio kann bereits laufende
Blocking-Jobs nicht durch `JoinHandle::abort` beenden. Kehrte `serve` vorher
zurück, konnten diese Jobs noch Timer der abgebauten Runtime abfragen.

`lifecycle` besitzt jetzt die tatsächlichen JoinHandles einschließlich ihrer
Nachkommen. Ein Verarbeitungsschritt wartet nach Ende oder Fehler auf den
Abbruch und Abschluss aller seiner Arbeiten, bevor der nächste beginnt.
Verwirft der äußere Shutdown den Schritt, übernimmt der äußere Scope dessen
Abschluss. Die Runtime bleibt bis dahin aktiv. Laufende synchrone Arbeit wird
abgewartet, nicht durch eine künstliche Wartefrist ersetzt.

Dies gilt gleichermaßen für Fehler, Registrierungswechsel, GUI-Ende, SIGTERM
und Ctrl+C. Erfasst sind auch Dispatch-Lanes, Fortschrittsmeldungen,
Projekt-Synchronisierung, MCP-Probes, Heartbeats samt Diagnose/Preview/Usage,
Release-Arbeiten und ihre Blocking-Jobs sowie verwaltete OpenCode-Hilfsarbeiten.
Beim Registrierungswechsel werden alte Listener und Lease-Tasks vor dem
Neustart abgeschlossen. Hintergrund-Panics werden mit Ursprung erhalten und
führen durch den geordneten Shutdown zum Fehler; konkurrierende Maintenance-
Fehler werden auch dann protokolliert, wenn ein anderer Select-Zweig gewinnt.

Journal, Session-Zuordnung, Prompt-Zustellmarkierungen und Handoff-Receipts
werden weder gelöscht noch zurückgesetzt. Die bestehende Wiederaufnahme liest
gespeicherte Antworten beziehungsweise den exakt zugehörigen abgeschlossenen
nativen Handoff-Toolaufruf. Sie wiederholt keine bereits erteilte Freigabe und
sendet keinen Ersatz-Prompt.

## Regressionstests

- `lifecycle::tests`: registrierte Timer und laufende Blocking-Jobs werden vor
  Runtime-Ende abgeschlossen; ein kontrolliertes Gate verhindert vorzeitigen
  Abschluss. Verschachtelte, verworfene Scopes bleiben im äußeren Lebenszyklus.
  Wiederholte Zyklen hinterlassen keine Tasks; Hintergrund-Panics gehen nicht
  durch verworfene Handles verloren.
- `questions::tests::completed_handoff_*`: Zyklusende mit laufender Maintenance
  zwischen Handoff und Receipt, Journal erneut öffnen, gleiche Session und
  Zustellmarkierungen erhalten, automatisch abschließen, keine erneute Freigabe.

## Historischer macOS-Vorfall

`BRIHAPO-5` blieb unter macOS mit 0.2.122 bei „Handoff running“ hängen.
Gemeldet wurden Tokio-1.54.1-Panics in `runtime/time/entry.rs:534`.
Die Korrektur schließt den oben beschriebenen Shutdown-Fehler. Sie belegt
nicht die Ursache des ursprünglichen Stillstands: Vollständige historische
Logs fehlen, und der macOS-Ablauf wurde hier nicht reproduziert. Für die
Untersuchung dieses Vorfalls sind eine entsprechende Reproduktion und die
zugehörigen Runner-/Handoff-Ereignisse erforderlich.
