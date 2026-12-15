# Factory-verwaltetes OpenCode (Vorschau)

Die zentrale OpenCode-Instanz ist Teil jedes `factoryd`-Starts. Persönliche
Dienste, Einstellungen und Logins werden nicht übernommen. Serverdatenbank
vor einem Upgrade auf Schema 35 sichern.

## Betrieb

`factoryd` startet und beaufsichtigt ein eigenes **OpenCode 2.4.1**, bindet
es an Loopback und hält dessen Zustand in einem privaten Verzeichnis neben
der Factory-Datenbank (`factory.sqlite3.opencode/`). Im Container wird das
Binary beim Image-Build installiert. Beim direkten Start lädt `factoryd` es bei
Bedarf in dieses private Verzeichnis, prüft die fest hinterlegte SHA-512-Summe
und verwendet es bei weiteren Starts wieder. Ein absoluter Pfad in
`FACTORY_OPENCODE_BIN` hat Vorrang; persönliche Installationen aus dem `PATH`
werden nicht übernommen. Es gibt keinen Gateway-Schalter.

Der Server erzeugt dort auch `model.key`. Dieser Schlüssel gewährt ausschließlich
Zugriff auf den Modellkatalog und Modellaufrufe, nicht auf Zugangsdaten oder die
Verwaltungs-API. `dev-local.sh runner` verwendet die lokale Datei automatisch.
Für Remote-Runner die Datei geschützt bereitstellen. Freigegebene Runner
können alle zentral freigegebenen Zugänge nutzen.

Den Runner statt mit `--opencode-registration` mit
`--managed-opencode /pfad/runner-opencode.json` starten:

```json
{
  "port": 4098,
  "model_key_file": "/pfad/runner-modellschluessel",
  "config": "/pfad/runner-optionen.jsonc"
}
```

`config` ist optional. Ohne `binary` oder `FACTORY_OPENCODE_BIN` lädt der Runner
OpenCode beim ersten Start in seinen eigenen privaten Cache neben dem Journal.
Der Download ist auf Linux x86-64 und ARM64 verfügbar und braucht `tar` und
`gzip`. Bei jedem Start wird die Version geprüft; ein vorhandener Cache
benötigt keinen Download. Der Runner startet
einen eigenen Loopback-Prozess mit privaten HOME-/XDG-Verzeichnissen neben dem
Journal und ohne geerbte Provider-Umgebungsvariablen. Die Verbindung zur Factory
erfolgt für Modellaufrufe über HTTPS oder einen lokalen Tunnel. Der Katalog
wird regelmäßig aktualisiert. Ist der Gateway nicht erreichbar, gibt es keinen
lokalen Fallback. Der frühere implizite Start des persönlichen
OpenCode-Hintergrunddiensts entfällt auch für alte Runner; explizit
registrierte Alt-Instanzen bleiben kompatibel.

Das Runner-Image wird mit `docker build -f deploy/Dockerfile.runner -t yoloforge-runner:development .`
gebaut und bringt das geprüfte Binary bereits mit. Pro Container eine eigene
Runner-ID und ein eigenes persistentes `/data` für Journal, Worktrees und
OpenCode verwenden. Dem Runner außerdem seine Zugangsdaten und die Datei mit
dem Modellschlüssel bereitstellen. `--server` muss auf die vom Runner erreichbare
Factory-URL zeigen. Ein getrenntes Docker-Netz ersetzt kein HTTPS: Für zwei
Container ist eine erreichbare HTTPS-Adresse (z. B. per Reverse Proxy) oder
ein lokaler Tunnel nötig; `127.0.0.1` allein verweist auf den Runner-Container.

Implementer-, Orchestrator-, Supervisor- und Memorizer-Sessions laufen auf den
Runnern. Das zentrale OpenCode im Server verwaltet Zugangsdaten für die
Modell-Anbieter, führt aber keine Aufgaben aus.

## Workflow-Tool für Implementer

Das verwaltete Runner-OpenCode bindet `factory_handoff` ein. Es hat keine
Zielparameter und gilt ausschließlich für den aktuellen Intent in der
zugehörigen Top-Level-Implementer-Session. Reviewer, Merger, Directs,
Discussion-/Read-only-Sessions und Subsessions erhalten dieses Tool nicht.
Es ist keine Merge-, Tag- oder Deployment-Berechtigung.

Der Server pinnt die Unterstützung über `AgentSpec.factory_handoff` am Auftrag.
Alte Aufträge ohne dieses Feld bleiben kompatibel und erhalten kein vermeintlich
funktionierendes Tool. Ein neuer geeigneter Turn von einem aktualisierten Server
und ein aktualisierter verwalteter Runner sind erforderlich; nicht verwaltete
OpenCode-Instanzen verwenden weiterhin die manuelle Rückgabe im Kopfmenü.

Der Tool-Aufruf läuft als eigene Permission-Aktion durch den authentifizierten
Runner-Kanal. Die Factory prüft Session, Rolle, Runner, Ownership-Epoch und
aktuelle Ausführung. Sie speichert den Wunsch und bestätigt ihn ohne zusätzliche
Git-Rechte oder pauschale Tool-Freigaben. Ablehnungen liefern dem Modell eine
konkrete Fehlermeldung. Der Agent soll nach bestätigter Übergabe seinen Bericht
abschließen, nicht behaupten, dass Review, Merge oder Deployment bereits erfolgt
seien. In manuell geführten Sessions wartet er auf die entsprechende
Nutzerrichtung, statt jede fertige Antwort automatisch zurückzugeben.

Nach Turn-Ende muss der Runner einen erfolgreichen Review-Snapshot und das
vollständige Archiv melden. Erst dann gibt die Factory die Session frei und
startet Review; Merger folgt nur nach der bestehenden Freigabe. Der Wunsch
überlebt Neustarts. Wiederholte Anfragen erzeugen keine zweite Übergabe.
Neuere manuelle oder eingereihte Nutzereingaben überholen ihn ausdrücklich:
zuerst deren Inhalt bearbeiten, danach gegebenenfalls erneut übergeben.
Ein fehlgeschlagener Turn, fehlender Snapshot oder unbestätigter Tool-Empfang
führt zu einem konkreten Intent-Blocker mit Wiederaufnahmeaktion.

Die bestehende Kopfmenü-Aktion „An Factory übergeben“ bleibt erhalten.
`factory_propose_follow_up_intent` in Directs bleibt separat und erhält dadurch keine
Übergaberechte.

Zusätzlicher zustandsloser Plugin-Test (Node.js ≥ 18):

```sh
node --test crates/factory-runner/tests/factory_handoff_tool.test.mjs
```

## Schnittstelle für die Oberfläche

Beim Verbinden mit einer Factory ohne Standardmodell zeigt der Desktop einen
Hinweis. **Zu den Modell-Anbietern** öffnet die passende Seite der
Factory-Einstellungen. Dort oben **OpenAI (ChatGPT)**
auswählen, **Hinzufügen** klicken und den Zugang benennen. Anschließend
die Anmeldung im automatisch geöffneten Browser mit dem angezeigten Code bestätigen. Die Factory
wartet im Anmeldedialog auf die Rückmeldung. Der Zugang erscheint
erst nach erfolgreicher Anmeldung und Modellabfrage in der Liste. Beim ersten
Zugang wählt die Factory automatisch ein Standardmodell aus dem Katalog, wenn
noch keines festgelegt ist. Der Hinweis führt zu **Default-Modelle**, wo sich
das Standardmodell und die optionalen Rollenmodelle ändern lassen. Der
Aufgaben-Dialog zeigt **Default** und das geerbte Implementer-Modell; die
Projekt-Rollen stehen unter **Projekteinstellungen → Modell-Anbieter → Agenten-Overrides**.
Einen abgelaufenen Zugang kann der Admin dort mit der gleichen
ChatGPT-Konto-ID erneut anmelden, ohne die Modellreferenzen umzuschreiben.

Für **Google Gemini**, **OpenRouter**, **Anthropic (Claude)** und **LiteLLM**
unter **Modell-Anbieter → Hinzufügen** einen Namen und den API-Schlüssel
eingeben. Bei **Ollama** kann der Schlüssel leer bleiben. Die Schlüssel
bleiben auf dem Server.

- **Google AI Pro oder Ultra:** In [Google AI Studio](https://aistudio.google.com/)
  das [monatliche API-Guthaben aktivieren](https://aistudio.google.com/docs/google-ai-plans#claim-api-credits),
  die Abrechnung für das Projekt einrichten und den
  [Gemini-API-Schlüssel](https://aistudio.google.com/apikey) in Factory eintragen.
  Das Browser-Kontingent des Abos gilt nicht für externe API-Aufrufe.
- **LiteLLM und Ollama:** Beim Hinzufügen die **Server-URL** eintragen, z. B.
  `http://litellm:4000` oder `http://localhost:11434`. Die Adresse muss vom
  Factory-Server aus erreichbar sein. Öffentliche Adressen benötigen HTTPS.
  Ohne Eingabe kann der Server wie bisher `FACTORY_LITELLM_URL` bzw.
  `FACTORY_OLLAMA_URL` als Vorgabe nutzen. Ollama zeigt nur Modelle mit
  Tool-Unterstützung.

**OpenCode (kostenlos):** Ohne Anmeldung oder API-Schlüssel unter **Modell-Anbieter**
hinzufügen. Factory übernimmt die verfügbaren kostenlosen Chat-Modelle mit
Tool-Unterstützung aus dem nativen OpenCode-Katalog. Verwaltete Runner verwenden
diesen Zugang direkt in ihrem eigenen OpenCode; sie brauchen dafür ausgehenden
Zugriff auf OpenCode. Kein automatischer Wechsel zu kostenpflichtigen Modellen.
Gratisangebote können sich ändern und manche behalten Eingaben zur
Modellverbesserung; siehe [OpenCode-Datenschutzhinweise](https://opencode.ai/docs/console/models#privacy).

### Claude Agent einrichten

**Claude Agent (OpenCode)** nutzt die [native OpenCode-Integration](https://opencode.ai/docs/claude-agent),
nicht den Factory-Zugang **Anthropic (Claude)**. OpenCode startet Claude Code
für Modellaufrufe und verwaltet weiterhin Sessions, Tools und Freigaben.
YoloForge installiert, authentifiziert und startet Claude Code nicht selbst.

**Kurzanleitung für die Desktop-App.** Voraussetzungen: Claude Code ist installiert
und bereits angemeldet, und du hast einen Admin-Zugang zur Factory. YoloForge bietet
keine Claude-Anmeldung oder -Registrierung an; es nutzt nur die vorhandene Anmeldung.

1. **Infrastructure:** einen lokalen Runner starten und warten, bis er verbunden ist.
   Die **Lokale Factory** bringt bereits einen mit.
2. **Factory-Einstellungen → Modell-Anbieter → Claude Agent (OpenCode) → Hinzufügen:**
   Namen eingeben, den Runner auswählen und **Bestehende Claude-Code-Anmeldung für
   diesen Runner freigeben** anklicken. Der Runner startet neu; bis die Modelle
   erscheinen, kann es eine Minute dauern. Danach den Zugang hinzufügen.
3. Optional, für die eigene globale `CLAUDE.md` und Hooks wie rtk: unter
   **Infrastructure** den runden Neustart-Button des Runners anklicken, den Haken
   **Meine Claude-Code-Einrichtung verwenden** setzen und bestätigen.
4. **Factory-Einstellungen → Default-Modelle → Agenten Overrides:** die
   Claude-Modelle je Agent auswählen und speichern.

Nur freigeben, wenn ausschließlich du diesem Runner Aufträge gibst: Sie laufen
über dein Claude-Abo. Einzelheiten und Runner ohne Desktop-App:

1. Auf dem lokalen Runner Claude Code ab Version 2.1.248 installieren und in
   den `PATH` des OpenCode-Dienstes aufnehmen. Unter dessen Benutzerkonto
   selbst anmelden. Bei einem verwalteten Runner das absolute Verzeichnis der
   Anmeldung explizit in der Runner-JSON (`--managed-opencode`) angeben,
   z. B. `"claude_agent_config_dir": "/home/operator/.claude"`. Das Verzeichnis
   muss dasselbe sein wie bei `claude auth login` (ggf. `CLAUDE_CONFIG_DIR` setzen).
   Bei einem Runner, den der Desktop angelegt hat, geht das ohne Datei: Der
   Dialog in Schritt 3 bietet dann **Bestehende Claude-Code-Anmeldung für
   diesen Runner freigeben** an (wie der Runner-Neustart nur mit Admin-Zugang,
   einer Factory mit Runner-Neustart und ohne laufende Aufträge). Der Button startet den Runner neu und
   trägt dabei, erst nach dem Beenden des alten Prozesses, nur
   `claude_agent_config_dir` (Ordner aus `CLAUDE_CONFIG_DIR` oder `~/.claude`)
   in die `managed-opencode.json` dieses Runners ein; er meldet niemanden an und
   speichert kein Token. Scheitert danach der Start, bleibt der Eintrag
   bestehen; dann den Runner unter Infrastructure starten. Sonst nach dem
   Eintrag den Runner neu starten.
   Dieser Eintrag ist die ausdrückliche Zustimmung, dass der Runner die
   Claude-Code-Anmeldung dieses Benutzers verwenden darf.
   Der Runner startet mit `--location local`; der verwaltete OpenCode-Dienst
   übernimmt keine persönlichen OpenCode-Logins.
   Unter macOS liegt die Claude-Code-Anmeldung im Anmelde-Schlüsselbund. Solange
   Claude Agent aktiv ist, verlinkt der Runner deshalb `~/Library/Keychains` in
   das isolierte `HOME` des verwalteten OpenCode und reicht `USER` durch. Damit
   ist der Anmelde-Schlüsselbund für alle Prozesse dieses OpenCode der
   Standard-Schlüsselbund, auch für Agenten-Shells (z. B. Git mit
   `credential.helper=osxkeychain`). Ein Runner ohne angemeldete
   GUI-Sitzung (launchd, SSH) kann einen gesperrten Schlüsselbund nicht nutzen.
   **Eigene Claude-Code-Einrichtung (optional):** OpenCode nutzt Claude Code nur
   für Modellaufrufe; Hooks und die globale `CLAUDE.md` gelten deshalb zunächst
   nicht. Unter **Infrastructure → Runner neu starten** schaltet
   **Meine Claude-Code-Einrichtung verwenden** sie ein (Runner-JSON:
   `"claude_code_setup": true`, nur zusammen mit `claude_agent_config_dir`).
   Der Runner lädt dann für alle Modelle und Aufträge die globale `CLAUDE.md`
   samt `@`-Importen auf eigener Zeile und führt `PreToolUse`- und
   `PostToolUse`-Hooks aus der `settings.json` dieses Ordners aus, z. B. rtk.
   Hooks laufen mit den Rechten des Runner-Benutzers; Hooks aus Repositories
   werden nie ausgeführt. Ein Hook, der nachfragen will (`ask`), blockiert den
   Aufruf. Ist die `settings.json` ungültig oder falsch aufgebaut, blockiert der Runner jeden
   Tool-Aufruf mit einem Hinweis, statt ohne Hooks weiterzuarbeiten.
   - Umgeschrieben werden nur Shell-Befehle, und nur solange die
     Berechtigungsregeln jeden Shell-Befehl und jedes Verzeichnis ohne Nachfrage
     erlauben. Sonst würden Regeln und „Dauerhaft erlauben“ den umgeschriebenen
     Befehl treffen; es läuft dann der ursprüngliche Befehl.
   - `if` gilt für Shell-Befehle (`Bash(rm *)`) und ist wie in Claude Code nur eine
     Annäherung: Jedes Wort darf der gesuchte Befehl sein, deshalb trifft `rm *`
     auch `git rm x`. Berechnete Namen wie `$X` erkennt der Runner nicht; für harte
     Verbote Berechtigungsregeln verwenden. Dateimuster wie `Edit(*.ts)` wertet er
     nicht aus: Solche `PreToolUse`-Hooks laufen bei jedem passenden Tool, dürfen
     aber nur blockieren; `PostToolUse`-Hooks mit Dateimuster laufen gar nicht.
   - `PostToolUse` sieht bei Hintergrundbefehlen nur die Startmeldung, nicht die
     spätere Ausgabe. Zum Schwärzen reicht der Hook dort also nicht.
   - Beim Beenden des Runners kann ein gerade laufender Hook übrig bleiben.
   - Nicht übernommen werden MCPs und Hooks für `mcp__…`, Plugins, andere
     Hook-Ereignisse und -Typen als `command`, Regeln aus `permissions` sowie
     `WebFetch`-Hooks für `fetch` im Code Mode von OpenCode.
   - Geänderte Hooks gelten sicher erst nach einem Runner-Neustart; Aufträge in
     einem neuen Arbeitsverzeichnis können sie schon vorher nutzen.
2. Der Runner verknüpft Claude Agent in seinem OpenCode beim Start selbst mit
   dieser bestehenden Anmeldung (`connect/external`, Methode „Claude Code login“,
   wie `/connect` → **Claude Agent**), aber nur, wenn `claude_agent_config_dir`
   gesetzt ist. Dabei meldet sich niemand an, es startet kein Login und kein
   Token verlässt den Rechner. Ist Claude Code dort nicht angemeldet, legt
   OpenCode die Verknüpfung trotzdem an und meldet einige Sekunden später
   `needs_auth`; der Runner schreibt OpenCodes Hinweis dann ins Runner-Log (beim
   Desktop `factory-runner.log`). Nach `claude auth login` den Runner neu starten.
   Nach einem Neustart meldet OpenCode das nicht erneut und listet die
   Claude-Agent-Modelle auch ohne Anmeldung; erst ein Modellaufruf scheitert dann.
   > **Nur für den eigenen Runner.** Ein Runner mit `claude_agent_config_dir`
   > führt jeden ihm zugewiesenen Auftrag über das Claude-Abo seines Benutzers
   > aus. In einer Factory mit mehreren Benutzern darf ein solcher Runner nur
   > Aufträge dieses Benutzers bekommen; sonst laufen Aufträge anderer über sein
   > Abo. Dort ist für gemeinsame Rollen der API-Key-Zugang „Anthropic (Claude)“
   > zu verwenden.
3. Im Desktop als Factory-Admin **Factory-Einstellungen → Modell-Anbieter →
   Claude Agent (OpenCode) → Hinzufügen** wählen. Namen eingeben und den lokalen
   Runner auswählen. Die Factory übernimmt alle von dessen OpenCode gemeldeten
   Claude-Agent-Modelle automatisch und aktualisiert die Liste, solange der Runner
   verbunden ist. Dabei wird kein Modell aufgerufen; Zugangsdaten bleiben lokal.
   Für einen bestehenden Zugang unter **Vorhandene Zugänge** auf Bearbeiten klicken
   und einmalig einen Runner zuordnen. Dort lässt sich der Runner später auch ändern.
4. Unter **Factory-Einstellungen → Default-Modelle → Agenten Overrides** oder
   **Projekteinstellungen → Modell-Anbieter → Agenten-Overrides** das Modell
   explizit für **Orchestrator, Implementer, Reviewer, Supervisor oder Memorizer**
   wählen. Für einen einzelnen Intent lässt es sich auch in der Modellauswahl
   des Aufgabendialogs setzen; bei einem neuen Direct in dessen Modellauswahl
   den dem Zugang zugeordneten Runner wählen.

Bei einer lokalen Factory können auch das Factory-Standardmodell und der zentral
ausgeführte Merger Claude Agent verwenden. Dafür `factoryd` mit
`--claude-agent-config-dir <absoluter Pfad, z. B. ~/.claude>` auf demselben Rechner
und mit demselben Benutzer starten, der in Claude Code angemeldet ist. Der
Merger verknüpft Claude Agent im Factory-eigenen OpenCode dann mit dieser
bestehenden Anmeldung (`connect/external`, Methode „Claude Code login“); die
Factory speichert oder überträgt dabei kein Claude-Token. Ohne diese Option lässt sich Claude Agent nicht neu als
Merger oder Standardmodell wählen; ein bereits gesetzter Merger meldet im
Merger-Tab, dass die Option fehlt. YoloForge bietet keine eigene Claude-Anmeldung
an: Ist der Benutzer des Factory-Servers noch nicht angemeldet, etwa auf einem
entfernten Linux-Server, meldet er sich dort selbst in Claude Code an, z. B. per
SSH mit `CLAUDE_CONFIG_DIR=<Ordner> claude auth login`.

> **Nur für eine Factory mit einem einzigen Benutzer.** Die Option darf nur
> eine Factory verwenden, die ein einzelner Benutzer mit seinem eigenen
> Claude-Abo betreibt. Eine Factory mit mehreren Benutzern darf sie nicht
> setzen, weil dann Aufträge anderer über dieses Abo liefen; dort ist der
> API-Key-Zugang „Anthropic (Claude)“ zu verwenden.

Mit der Option kann jedes Projekt den Merger auf dieses Abo stellen, und das
Factory-eigene OpenCode erhält dessen `PATH` und
Zugriff auf den Login-Schlüsselbund. Ist eine Rolle auf Claude Agent festgelegt,
wird der Intent ausschließlich auf dem zugeordneten Runner gestartet. Ist dieser
offline, bleiben seine zuletzt erkannten Modelle sichtbar und der Intent wartet.
Es gibt keinen automatischen Kontowechsel. Meldet OpenCode ein Modell nicht mehr,
verschwindet es aus der Auswahl; bereits gespeicherte Modellbindungen werden
nicht auf ein anderes Modell umgestellt.

**OpenCode Console:** Separater, kostenpflichtiger Zugang. In der
[OpenCode Console](https://opencode.ai/console) anmelden, Guthaben hinterlegen und
den API-Schlüssel in Factory eintragen. Der Schlüssel bleibt auf dem Server.
Factory listet die kostenpflichtigen Chat-Modelle des Console-Workspaces mit
Tool-Unterstützung auf; OpenCode Go ist ein separates Abo und nicht enthalten.

**GitHub Copilot:** Unter **Modell-Anbieter** direkt **GitHub Copilot** auswählen,
einen Zugang benennen und im Browser den angezeigten Gerätecode bestätigen.
Factory nutzt die GitHub.com-Anmeldung von OpenCode. Das GitHub-Konto braucht
Copilot-Zugriff; LiteLLM und ein API-Schlüssel sind nicht nötig. GitHub
Enterprise mit eigenem Anmeldehost ist noch nicht angebunden.

Für die zusätzlichen Anbieter müssen Factory-Server, Desktop und Runner aktualisiert sein.
Der Papierkorb entfernt einen Zugang nach Bestätigung samt gespeicherten
Zugangsdaten und zugehörigen Standard- und Rollen-Einstellungen. Solange ein
offener Intent auf diesen Zugang festgelegt ist, kann er nicht gelöscht werden.

Die Control-API verwendet die normale Factory-Anmeldung. Typen stehen in
`crates/factory-protocol/src/models.rs`.

1. `GET /v1/model-settings` liefert den Katalog und die Factory-Defaults.
2. Als Admin einen neuen Zugang mit
   `POST /v1/model-settings/accesses/{access}/openai/oauth/start` anstoßen.
   `access` ist `factory-openai-<UUID>`, der Body ist `{"name":"OpenAI Arbeit"}`.
   Antwort: `attemptID`, `url`, `instructions`, `mode`. Den Browser-/Device-
   Login anzeigen; diese Werte nicht persistieren oder protokollieren.
   Danach `POST .../openai/oauth/complete` mit `{"attempt_id":"…","code":null}`
   (bei `mode: "code"` den Code einsetzen). Die Factory verknüpft den Login
   dauerhaft mit der Zugangs-ID und lädt den Modellkatalog von OpenCode.
   Für ein zweites Konto eine neue Zugangs-ID anlegen; keine aktive
   Konto-Umschaltung pro Lauf.
3. `GET /v1/model-settings/accesses/{access}/status` zeigt `not_connected`,
   `ready` oder `unavailable`. `ready` bedeutet, dass ein nicht abgelaufener
   Login vorhanden ist, nicht, dass der Provider einen Modellaufruf bestätigt hat.
   Wenn die Factory den ersten Default setzt, liefert die Login-Antwort
   `automatic_default`. Für Änderungen `PUT /v1/model-settings` verwenden.
4. `GET/PUT /v1/projects/{id}/models` liest/ändert die vier optionalen
   Projekt-Rollenmodelle. `POST /v1/tasks/submit-with-model` nimmt
   `{"submission":{…},"implementer":null}` an; `null` ist **Default**.
   Eine konkrete Auswahl ist `{"access_id":"…","model_id":"…"}`.
   `GET /v1/tasks/{id}/models` zeigt die gespeicherte Auflösung.

Reihenfolge: Aufgabenauswahl (Implementer) → Projektrolle → Factory-Rolle →
Factory-Standardmodell. Die vier Ergebnisse werden beim Einreihen gespeichert.
Der Memorizer hat eine eigene Modellauswahl unter **Default-Modelle** und in den
erweiterten Projekteinstellungen. Ältere Aufgaben ohne Memorizer-Modell
übernehmen bei der Auswertung die dann gültige Projekt-/Factory-Auswahl.
Bei einer abweichenden Modellauswahl werden vorhandene Sessions nicht
wiederverwendet. Beim ersten Standardmodell werden bisher nicht zugewiesene
Legacy-Promptaufgaben einmalig daran gebunden, statt sie erneut einzureihen.

## Abnahme und Grenzen

Die Rust-Gateway-Tests verwenden simulierte OAuth-/Responses-Endpunkte.
Ein separater Test startet ein echtes isoliertes OpenCode 2.4.1 ohne
Provider-Logins. Die echte ChatGPT-Abnahme mit zwei Konten und echten
Modellaufrufen steht noch aus; siehe
[Spike](../spikes/opencode/managed_access/README.md).

Die automatische OAuth-Token-Erneuerung für ChatGPT fehlt; abgelaufene Zugänge
blockieren ohne Kontowechsel.
Die zentrale OpenCode-Datenbank bleibt der Credential-Speicher. API-Schlüssel
und OAuth-Tokens werden nicht an Runner übergeben. Der native Gratiszugang
braucht keinen Eintrag im Credential-Speicher.
