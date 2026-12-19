# Automatischer Abschlussabgleich für Chats

Ein sichtbarer Antworttext allein beendet keinen Factory-Befehl. Der Runner prüft
weiterhin die native Ausführung, offene Session-Items und die Prompt-Warteschlange.
Erst nach dem Versiegeln der Inbox folgen Snapshot, Archiv und Ergebnisbestätigung.
Währenddessen meldet er `finalizing` statt weiterhin `running`; Snapshot-Fehler
benennen die Ursache und werden mit demselben lokalen Lauf erneut versucht.

## Prompt gleichzeitig mit dem Abschluss

Android und Desktop wählen `/queued-prompt` anhand ihres letzten Snapshots.
Zwischen dieser Auswahl und dem Request kann der Runner die Inbox versiegeln
oder den Befehl abschließen. Für einen gewöhnlichen Chat-Prompt (`queue`) legt der
Server dann unter derselben Transaktion eine Direct-Fortsetzung in der vorhandenen
relationalen Warteschlange ab. Bereits wartende Fortsetzungen werden nicht überholt.
Das funktioniert auch ohne ein vom Client gesetztes `allow_continuation`.

- Ein aktiver oder noch finalisierender Befehl wird weder beendet noch erneut
  gestartet. Die Fortsetzung wartet auf seinen tatsächlichen Abschluss.
- Ein abgeschlossener Befehl kann die nächste Fortsetzung sofort zulassen.
- Request-ID, Payload und Antwort bleiben über die bestehende Request-Receipt
  idempotent. Verlorene HTTP-Antworten erfordern keinen neuen Prompt.
- `steer` und `interrupt` werden nicht still in eine Fortsetzung umgedeutet.
- Archivierung, Löschung, Pause, Terminierung, Ownership und gesperrte Sessions
  behalten ihre bestehenden Schutzprüfungen.

Der Scheduler korrigiert zusätzlich `queued`/`running`/`waiting_input` eines
Direct-Streams, wenn dessen aktueller Befehl bereits terminal ist, kein anderer
Befehl auf dem Stream aktiv ist und Runner samt Ownership-Epoche übereinstimmen.
Andere Stream-Zustände bleiben erhalten; Pause und Terminierung werden respektiert.
Es gibt keinen Timeout, der einen tatsächlich laufenden Chat zwangsweise freigibt.

Beide Clients verwenden dieselbe serverseitige Korrektur. Es werden weder Chats
noch Historien gelöscht oder zusätzliche Zustandskopien eingeführt.

## Datenbankfreie Regressionstests

```sh
cargo test --locked -p factoryd --lib stateless_direct
```

Die Tests kombinieren Befehlsstatus, Fortschrittsphase, Inbox-Seal,
Runner-Unterstützung und bereits wartende Fortsetzungen. Weitere Fälle schützen
aktive Befehle, fremde Ownership, Pause/andere Stream-Zustände sowie die
Veröffentlichung des Engineers. Die Tests laufen auch über den bestehenden
`stateless_`-Filter von `scripts/preflight.py --scope native`, ohne Testdatenbank.
