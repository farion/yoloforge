# Tokenverbrauch der Factory

## Aktuelle Regeln

- ChatGPT läuft direkt über OpenCodes nativen OpenAI-Provider. Die Factory
  vermittelt nur Zugangsfreigaben, keine Modellanfragen. Native Ausgabelimits,
  Varianten, Freeform-Tools, Session-Affinität und WebSocket-Transport bleiben
  erhalten. OAuth-Refresh übernimmt ausschließlich das zentrale native OpenCode.
  Einzelheiten und Stand anderer Provider: [Verwaltetes OpenCode](managed-opencode.md).
- Auch Copilot, Gemini, Anthropic, OpenRouter, LiteLLM und Ollama senden direkt.
  Copilot-/Ollama-Discovery und Copilot-Header kommen aus den gepinnten nativen
  Plugins; der Katalog liefert die verfügbaren Modellfenster.
- Verwaltete Runner begrenzen bei großen Modellfenstern das Eingabebudget
  (`limit.input`) auf 220.000 Tokens. Mit OpenCodes Standardreserve von 15 %
  beginnt die automatische Zusammenfassung bei etwa 187.000 Tokens. Kleinere
  oder unbekannte Fenster und explizite `compaction`-Einstellungen in der
  Runner-Konfiguration bleiben unverändert. Das gilt für Chats und Intents
  auf dem Runner. Das gespeicherte Archiv bleibt vollständig.
- Ein neuer Intent erhält eine frische Implementer-Session. Nur ausdrücklich an
  eine Session gesendete Fortsetzungen, Nutzerantworten und Nacharbeiten bleiben
  im bisherigen Kontext. Die Titelvergabe bestimmt nicht die Session-Zuordnung.
- Verwaltete Runner und der Factory-Merger bringen RTK OSS **1.3.0** mit.
  Container installieren es beim Build. Native Starts laden es bei Bedarf in
  ihren privaten Cache. Archiv **und Binary** werden gegen eingebettete SHA-256-
  Prüfsummen geprüft; ein beliebiges `rtk` aus dem persönlichen PATH reicht nicht.
  `FACTORY_RTK_BIN` erlaubt eine vorinstallierte Datei mit derselben Prüfsumme.
  Windows verwendet das mitgelieferte `tar.exe` zum Lesen des geprüften ZIPs.
- Caveman **5.1.0** ist mit unverändertem Original-Skill und Apache-Lizenz
  eingebettet. Der Skill wird in beiden verwalteten Umgebungen automatisch
  aktiviert. Ultra-/Wenyan-Modi und der Caveman-Proxy werden nicht installiert.
  Die unveränderte Drittanbieter-Skilldatei ist länger als 1.000 Zeichen;
  zusätzliche eigene Token-Spar-Anweisungen bleiben darunter.
- Das native Plugin delegiert Shell-Rewrites an `rtk hook opencode` der
  gepinnten Binary. Vor einer Änderung prüft es zusätzlich den ursprünglichen
  Einzelbefehl gegen die tatsächlichen nativen Session-Permissions.
  Zusammengesetzte Befehle und Shell-Expansionen bleiben unverändert.
  Die Ausgabe wird nicht nachträglich aus der gespeicherten Unterhaltung
  entfernt. RTK kann mit `rtk bypass …` umgangen werden; vollständige Ausgaben
  bleiben über die von RTK angebotene Wiederherstellung erreichbar.
  Ein fehlgeschlagenes Rewrite führt den ursprünglichen Befehl aus.
- Ohne explizites Limit lesen `read`, `grep` und `glob` höchstens 100 Zeilen,
  25 Treffer beziehungsweise 40 Pfade. Explizite Limits und Offsets bleiben
  unverändert. Große Testläufe sollen vollständige Logs in Dateien schreiben
  und nur Ergebnis, Fehler und Logpfad zurückgeben; Exitcodes bleiben erhalten.
- Modell und Reasoning werden durch diese Optimierungen nicht verändert.
- Git versucht zuerst Ancestry/Fast-forward und `merge-tree`. Bei Konflikten
  folgen isolierte Git-ORT-Versuche mit Renormalisierung und den Algorithmen
  Histogram, Patience und Minimal. Nur danach wird der Konflikt dem Agenten
  übergeben. Es gibt keine pauschale `ours`-/`theirs`-Auflösung, kein Verwerfen
  lokaler Änderungen und keinen Force-Push. Beide Eltern bleiben enthalten;
  der Kandidat muss weiterhin die bestehenden Prüfungen bestehen.

Persönliche OpenCode-Konfiguration, Skills und Logins werden nicht verändert.
Die Regeln liegen im gemeinsamen Backend und gelten gleichermaßen für Android
und Desktop; sie benötigen keinen neuen UI-Schalter.

## Gemerkte weitere Maßnahmen

1. Verbrauch pro Rolle/Session, Komprimierungen und große Tool-Ausgaben sichtbar
   machen; Input, Output, Reasoning und Cache getrennt ausweisen.
2. Orchestrator-Reparaturversuche begrenzen und automatisch auf eine geeignete
   Ersatzstrategie wechseln.
3. Nebenrollen gezielt mit günstigeren Modellen betreiben; Supervisor nur bei
   relevanten Änderungen auslösen.
4. Bei Review-Fortsetzungen doppelt übertragene Historie durch aktuelle Findings
   und Änderungen ersetzen.
5. Tool-Ausgaben klein halten und die Wirkung anhand vergleichbarer Intents
   messen, nicht anhand pauschaler Einsparversprechen.
