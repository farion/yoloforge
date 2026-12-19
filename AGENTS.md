## Logik

- Kaschieren ist nicht erlaubt. Fehler müssen nachhaltig an ihrer Ursache behoben werden. Falsche Architektur, unnötige Verarbeitung und verletzte Anforderungen sind zu korrigieren oder zu entfernen, nicht durch frühere Anzeigen, zusätzliche Statusmeldungen, Sonderfälle oder Workarounds zu verdecken. Eine Symptombehandlung gilt nicht als abgeschlossene Fehlerbehebung. Regressionstests müssen die Anforderung und die behobene Ursache absichern.

- Intents dürfen nie stehen bleiben. Es muss immer eine automatische Lösung geben. Ausnahme nur falls eine explizite Nutzerinteraktion benötigt wird oder ein konkretes technisches Problem vorliegt.

- "ungeklärt", "nicht nachgewiesen", "Ausführungsnachweis" und ähnliche Formulierungen oder Begründungen sind nicht toleriert. Insbesondere sind das keine gewünschten Intent Status. Weder in der GUI noch intern. Falls solche Formulierungen vorkommen sind diese umgehend zu entfernen oder falls es sich um eine Argumentation handelt diese Argumentation als falsch und sinnfrei anzusehen.

- Ein Status muss sagen, was gerade passiert, worauf gewartet wird oder welcher konkrete Fehler den nächsten Schritt verhindert. Interne Unklarheit darf nicht als angebliche Aufgabe an den Nutzer weitergereicht werden.

## Git

- Chats arbeiten direkt im vorhandenen Projekt-Checkout. Kein automatischer Git-Aufruf, Fetch, Branchwechsel, Worktree, Snapshot, Commit, Checkpoint, Review oder Ergebnis-Publish im Chat-Lebenszyklus. Git im Chat nur auf ausdrücklichen Nutzerauftrag. Folge-Intents übernehmen ausschließlich den Auftragstext, keinen automatisch erzeugten Git-Arbeitsstand. Der Chatabschluss darf weder von Git noch von einem vollständigen Historienexport abhängen.

- In YoloForge ist es nie ein Problem wenn Dateien geändert worden sind. Diese Situation darf nie einen Git Commit o.Ä. blockieren. Es gibt immer einen Weg zu mergen. Einzig valide Ausrede warum etwas nicht gemerged werden kann ist wenn nachweislich die Festplatte brennt.

## Datenbank

- es müssen best practices einer relationalen Datenbank angewendet werden. Keine Duplizierung von Daten, keine möglichen Inkonsistenzen.

## Apps und GUI

- Android App und Desktop GUI müssen funktional immer auf dem gleichen Stand sein und abgesehen von anderer Darstellung in der UI prinzipiell gleich funktionieren. Ausnahme sind die Factory-Einstellungen, diese existieren nur in der Desktopo GUI.

## Test und Deployment

- Vor jedem Push `python3 scripts/preflight.py --commit <zu-pushender-commit>` ausführen. Fehler reparieren und den neuen Commit erneut prüfen; keine Hooks mit `--no-verify` umgehen. Für den aktuellen Arbeitsstand: `python3 scripts/preflight.py`. Lokal und in CI laufen dieselben datenbankfreien Logiktests über dieses Skript. Keine Testdatenbanken oder Factory-Dienste starten, auch nicht in CI. Geschäftsentscheidungen aus Datenbankzugriffen herauslösen und direkt testen. Plattform-Builds und Release-Paketprüfungen bleiben zusätzlich in CI.

- keine unnötigen langlaufenden Tests starten. Insbesondere keine Testdatenbanken oder ähnliche Infrastruktur verwenden.

- keine unnötige Datensicherung. Backups nur auf expliziten Wunsch.

## Oberflächen

- Statusfarben gelten einheitlich auf Desktop und Android: Rot = Fehler, Lila = Nutzerinteraktion erforderlich (Antwort, Entscheidung, Freigabe oder Abnahme), Gelb = wartend, Grün = in Ordnung/bereit, Blau = arbeitet. Grau bleibt für inaktive/neutrale Zustände. Allgemeine Warnungen und Hinweise bleiben gelb; dekorative Akzente und native OpenCode-Inhalte bleiben unverändert. Status zusätzlich durch Text und passende Symbole vermitteln, nicht allein durch Farbe.
- Petrol kennzeichnet Factory-Herkunft (Prompts, automatische Factory-Blöcke und Übergaben), keine Nutzerinteraktion. Factory-Prompts erhalten den Balken links, Übergaben rechts. Native Übergabe-Toolaufrufe bleiben an ihrer ursprünglichen Stelle; der separate Übergabeblock folgt der Abschlussantwort.

- Die OpenCode Ansicht stellt die Daten des OpenCode Servers möglichst genauso dar wie das echte OpenCode.
- Es dürfen keine OpenCode Inhalte versteckt werden. Im Zweifel als Plaintext anzeigen.

## Technik

- Das Projekt verwendet Rust Edition 2021
