# Originale OpenCode-Session auf SSH-Runnern

Der Runner-Helfer kann über einen bestehenden SSH-Zugang aufgerufen werden. Auf dem Zielhost muessen `factory-runner` mit `--open-session` und
`opencode` im PATH liegen. Der laufende Runner wird dabei nicht neu registriert,
nicht gestoppt und sein Journal nur lesend geoeffnet.

## Verbindung zuordnen

Lokale Datei `$XDG_CONFIG_HOME/yoloforge/ssh.json`, standardmaessig
`~/.config/yoloforge/ssh.json`; alternativ `YOLOFORGE_SSH_CONFIG`:

```json
{
  "00000000-0000-0000-0000-000000000001": {
    "host": "mein-runner-ssh-alias",
    "server": "http://127.0.0.1:7432",
    "journal": "/home/me/yoloforge/runner.sqlite3"
  }
}
```

Der Schluessel ist die echte Runner-ID. `server` muss der im Runner-Journal
gespeicherten Factory-URL entsprechen. `journal` ist der Pfad auf dem Zielhost.
Optional kann `opencode_registration` fuer nicht projektgebundene Alt-Sessions
gesetzt werden. Die Konfiguration enthaelt keine Passwoerter. SSH-Alias,
Schluessel und Host-Key-Pruefung werden von der vorhandenen SSH-Konfiguration
uebernommen; es gibt keine automatische Provisionierung.

Auf dem Runner-Host öffnet `factory-runner --open-session COMMAND_ID` die vorhandene Session im Terminal. Für einen interaktiven SSH-Aufruf ist `ssh -t` nötig.
OpenCode liest seine Service-Zugangsdaten ausschliesslich auf dem Runner-Host.
Der Helfer prueft Journalidentitaet, konkrete Command-ID, aufgezeichneten
OpenCode-Endpunkt, existierende Session und Arbeitsordner. Es wird kein neuer Prompt gesendet.

## Remote-Bereitschaft und Anmeldung

Für eine vorhandene Agent-Session kann der Helfer nichtinteraktiv verwendet werden.
`factory-runner --open-session COMMAND_ID --session-readiness` prueft dieselbe
Identitaets-/Workspacebindung und liest Provider-/MCP-Status auf dem Runner.
Er braucht keinen Factory-Token und nimmt keinen Runner-Prozesslock.

## Abnahme und Grenzen

- Tests fuer lesenden Journalzugriff bei gehaltenem Runner-Lock, falsche
  Journalidentitaet, Shell-Quoting und ungueltige SSH-Ziele bestanden.
- `scripts/smoke-runner-attach.py` hat die bestehende Minesweeper-Session lokal
  ohne Factory-Token mit erfolgreicher Rueckkehr geoeffnet.
- Der Bereitschaftshelfer wurde lokal gegen die echte OpenAI-Session ohne
  Factory-Token bei laufendem Runner geprueft.
- Vor der ersten Agent-Session kann der bestätigte PrepareWorkspace-Auftrag verwendet werden: derselbe lesende Journalhelfer oeffnet den nativen
  OpenCode-Projekt-Anmeldeeinstieg oder liest Bereitschaft. `--inspect-model`
  uebergibt ausschliesslich das explizite aktuelle Projektmodell fuer die Diagnose,
  ohne Profil-/Sessionaenderung. Ein Test prueft die GET-Aufrufe ohne Agentzustand,
  Factory-Token oder Runner-Prozesslock.
- `scripts/smoke-ssh-readiness.py` prueft zusaetzlich den echten SSH-Hop ueber
  einen temporaeren Loopback-sshd mit eigenem Client-/Hostschluessel, festem
  lesenden Helferkommando und gepinntem known_hosts-Eintrag. Bestanden; kein
  System-sshd und keine Benutzer-SSH-Konfiguration werden veraendert.
- Der SSH-Hop auf einen separaten Host und echte Remote-OAuth-Anmeldung sind
  noch nicht abgenommen. Es wurde kein Zielhost aktualisiert.
