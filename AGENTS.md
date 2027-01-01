## Logik

- Bei widersprüchlichen Implementierungen gilt als Vorrangregel zuerst Desktop vor Android, danach neuer Code vor altem Code. Die maßgebliche Fachentscheidung durch Verhaltenstests absichern und die betroffenen Clients auf denselben Stand bringen.

- Kaschieren ist nicht erlaubt. Fehler müssen nachhaltig an ihrer Ursache behoben werden. Falsche Architektur, unnötige Verarbeitung und verletzte Anforderungen sind zu korrigieren oder zu entfernen, nicht durch frühere Anzeigen, zusätzliche Statusmeldungen, Sonderfälle oder Workarounds zu verdecken. Eine Symptombehandlung gilt nicht als abgeschlossene Fehlerbehebung. Regressionstests müssen die Anforderung und die behobene Ursache absichern.

- Bestehende Lösungen verwenden, nicht nachbauen. Wenn eine Funktion bereits durch etablierte Werkzeuge, Bibliotheken, Protokolle oder vorhandene Projektmechanismen abgedeckt ist, sind diese zu nutzen. Eigenimplementierungen und parallele Ersatzmechanismen dürfen erst nach vorheriger Besprechung und ausdrücklicher Zustimmung des Nutzers gebaut werden. Vorher sind die bestehende Lösung, die konkrete Anforderungslücke und die Gründe für eine Abweichung darzulegen. Das gilt insbesondere für Git-Transport und -Synchronisierung: native Git-Mechanismen nutzen, keine selbstgebauten Export-, Bundle- oder Synchronisierungsverfahren als Ersatz einführen.

- Intents dürfen nie stehen bleiben. Es muss immer eine automatische Lösung geben. Ausnahme nur falls eine explizite Nutzerinteraktion benötigt wird oder ein konkretes technisches Problem vorliegt.

- "ungeklärt", "nicht nachgewiesen", "Ausführungsnachweis" und ähnliche Formulierungen oder Begründungen sind nicht toleriert. Insbesondere sind das keine gewünschten Intent Status. Weder in der GUI noch intern. Falls solche Formulierungen vorkommen sind diese umgehend zu entfernen oder falls es sich um eine Argumentation handelt diese Argumentation als falsch und sinnfrei anzusehen.

- Ein Status muss sagen, was gerade passiert, worauf gewartet wird oder welcher konkrete Fehler den nächsten Schritt verhindert. Interne Unklarheit darf nicht als angebliche Aufgabe an den Nutzer weitergereicht werden.

- MCPs sind immer optionale Zusatzwerkzeuge, niemals Ausführungsvoraussetzungen. Fehlende, nicht erreichbare, nicht unterstützte, nicht freigegebene oder fehlerhafte MCPs dürfen NIE Chats, Intents, Runner-Auswahl, Session-Fortsetzungen oder die Zustellung einer Nachricht blockieren. Das gilt auch für historisch als „required“ gespeicherte MCPs. MCP-Anbindung läuft unabhängig im Hintergrund; nicht nutzbare MCPs werden ausgelassen, ohne Wiederholungsschleife oder Nutzerfreigabe für den eigentlichen Auftrag. Zugriffsrechte der MCPs bleiben dabei wirksam.

## Chats und Intents

- Chats sind direkte Unterhaltungen mit dem Agenten, keine Factory-Umsetzungsaufträge. Der Runner löst anhand seines Stammverzeichnisses und der Projekt-ID sein eigenes Repository und das dauerhafte Main-Arbeitsverzeichnis auf und stellt es bei Bedarf bereit. Persönliche Projektkopien und serverseitige absolute Pfadzuordnungen sind dafür weder Quelle noch Voraussetzung. Vorhandener Branch, Index und Änderungen bleiben erhalten. Direkte Dateiänderungen bleiben dort; sie lösen keinen automatischen Factory-Workflow aus.

- Automatische Git-Verarbeitung für Chats dient ausschließlich der runnerseitigen Bereitstellung eines fehlenden Projekt-Repositories/Main-Arbeitsverzeichnisses. Bestehende Arbeitsverzeichnisse werden nicht aktualisiert, zurückgesetzt oder bereinigt; keine Worktrees je Chat oder Prompt, Branchwechsel, Snapshots, Commits, Checkpoints, Reviews oder Ergebnis-Publishes. Git durch den Chat-Agenten nur auf ausdrücklichen Nutzerauftrag. Der Chatabschluss und die Anzeige der Antwort samt Aktionslinks dürfen weder von Git noch von einem vollständigen Historienexport abhängen.

- Dauerhafte Runner-Projekt-Checkouts verwenden denselben eigenständigen Hintergrund-Sync wie lokale Kopien. Kein Chat-Zustand sperrt Git-Transfer, Integration oder die konfliktfreie Übernahme bestätigter Factory-Stände. Nur konkurrierende Schreibvorgänge am selben Checkout koordinieren. Offene Dateien erhalten und unfertige Chat-Arbeit nicht veröffentlichen. Nach erfolgreicher Chat-Umsetzung mit Inhaltsänderungen startet der Sync sofort für diesen Checkout; reine Unterhaltungen lösen keine Einreichung aus. Der Chat-Agent führt dafür keine Git-Befehle aus. Die Fünf-Minuten-Automatik nach Inhaltsruhe und dauerhaft zugestellte manuelle Aufträge bleiben unabhängig erhalten; unveränderte Ereignisse verlängern die Frist nicht. Chatabschluss und Antwortanzeige warten niemals auf Commit, Integration oder Rücksynchronisierung. Vorübergehende Sync-Fehler werden automatisch erneut bearbeitet. Kein Branchwechsel, kein zusätzlicher Chat-Worktree und keine Überschreibung lokaler Arbeit. Native lokale Git-Transfers registrierter Pfade bevorzugen; allein die Factory autorisiert den integrierten Stand. „Lokal verfügbar“ im Chatfuß darf nur auf tatsächlichen Übernahmebestätigungen der betreffenden registrierten Kopien beruhen, niemals auf Agentenabschluss oder Cache-Bereitschaft.

- Intents sind explizite Umsetzungsaufträge im Factory-Workflow. Arbeitsbereichsvorbereitung, Git-Verarbeitung, Review und Integration gehören ausschließlich in die dafür vorgesehenen Intent-/Factory-Abläufe, soweit der jeweilige Auftrag diese erfordert. Diese Abläufe dürfen nicht auf Chats übertragen werden.

- Ein Folge-Intent aus einem Chat übernimmt keinen automatisch erzeugten Git-Arbeitsstand. Bei Vorschlägen öffnet der Link das bearbeitbare Intent-Formular; erst die Bestätigung speichert den Entwurf oder reiht den Intent ein. Auf ausdrücklichen Nutzerauftrag dürfen Agenten im aktuellen Projekt Intents direkt über die Factory-Tools anlegen und Abhängigkeiten verwalten. Ein Sammelauftrag genügt, ohne weitere Einzelbestätigungen. Ein Chat wird nicht allein durch eine Antwort oder Dateiänderung zum Intent.

## Git

- In YoloForge ist es nie ein Problem wenn Dateien geändert worden sind. Diese Situation darf nie einen Git Commit o.Ä. blockieren. Es gibt immer einen Weg zu mergen. Einzig valide Ausrede warum etwas nicht gemerged werden kann ist wenn nachweislich die Festplatte brennt.

## Datenbank

- es müssen best practices einer relationalen Datenbank angewendet werden. Keine Duplizierung von Daten, keine möglichen Inkonsistenzen.

## Apps und GUI

- Bei Änderungen an `desktop.json` und allen darin gespeicherten Typen (auch verschachtelten Entwürfen) die Abwärtskompatibilität sichern. Neue Felder dürfen bestehende Dateien nicht ungültig machen. Die Versionsprüfung und Migration in `crates/factory-gui/src/persistence/format.rs` mitprüfen; `#[serde(default)]` allein genügt bei der strikten Rückprüfung nicht. Mit einer festen älteren Datenstruktur testen, dass Start, Speichern und Neustart die Anmeldung aus `last-factory.json`, Entwürfe und Einstellungen erhalten. Unbekannte oder fehlerhafte Daten weiterhin vor Überschreiben schützen.

- Desktop-GUI und Android-App müssen funktional immer auf dem gleichen Stand sein. Die iOS-App ist noch nicht implementiert; sämtliche iOS-Vorgaben in diesen Anweisungen gelten erst, sobald dieser Client implementiert ist. Ab dann sind Änderungen an Funktionen und Bedienabläufen für alle drei Clients umzusetzen. Die Darstellung darf sich je nach Gerät unterscheiden.
- Android und iOS teilen sich die Geschäftslogik und die adaptive Oberfläche mit Compose Multiplatform. Plattformspezifischen Code nur einsetzen, wenn er technisch notwendig ist.
- Factory- und Projekt-Einstellungen unterliegen ebenfalls der funktionalen Gleichwertigkeit der Clients. Die mobile Geschäftslogik und adaptive Einstellungsoberfläche werden gemeinsam mit Compose Multiplatform umgesetzt. Die iOS-App erhält keine Hintergrundbenachrichtigungen. Sie aktualisiert sich im Vordergrund live und synchronisiert sich bei jeder Rückkehr in den Vordergrund automatisch.

## Performance

- Requests zum Laden von Ansichten dürfen grundsätzlich keine zusätzlichen Statusabfragen auslösen.
- Frontend-Requests dürfen keine umfangreichen Berechnungen oder Live-Abfragen an externe Systeme auslösen oder darauf warten. Solche Arbeiten müssen unabhängig vom Request im Hintergrund erfolgen; Ansichten greifen auf bereits verfügbare Daten zu, damit Antwortzeiten kurz und vorhersehbar bleiben.

## Test und Deployment

- Tests führen die zu prüfende Produktivlogik aus und prüfen beobachtbares Verhalten anhand unabhängiger Erwartungen. Produktivquelltext im Normalfall weder als Testdaten einlesen noch nach Zeichenfolgen, Funktionsnamen, Formatierung oder Aufrufreihenfolge durchsuchen. Nur wenn die Quellstruktur selbst eine verbindliche Anforderung ist (z. B. Architekturgrenzen), ist eine begründete statische Prüfung zulässig. Keine Geschäftslogik im Test nachbauen. Wiederkehrenden Testaufbau über vorhandene, fachlich passende Fixtures teilen.

- SDKs, JDKs, Toolchains, heruntergeladene Laufzeiten, Build-Caches, temporäre Dateien und Test- oder Crashlogs gehören weder in den Quellbaum noch in Review-Snapshots, Commits oder Übergaben. Das gilt ausdrücklich auch für `.factory/`. Vorhandene Installationen und Runner-Caches nutzen; fehlende Werkzeuge ausschließlich außerhalb des Checkouts bereitstellen. Temporäre Ausgaben im System-Tempverzeichnis ablegen. Keine lokalen Installationen mit `git add -f` aufnehmen.
- Vor jeder Übergabe die geänderten und neu angelegten Dateien auf Build-Artefakte prüfen. Eigene versehentlich erzeugte Artefakte vor der Übergabe entfernen, fremde Änderungen erhalten. Ins Projekt gehören reproduzierbare Installationsskripte, Versionsangaben und Prüfsummen, keine lokal installierten Werkzeuge.

- Builds und Compile-Checks müssen ohne Compiler-Warnungen durchlaufen, einschließlich aller Test-Targets. Warnungen an ihrer Ursache beheben, nicht durch `allow`-Attribute, deaktivierte Warnungen oder vergleichbare Unterdrückung kaschieren.

- Rust-Produktivcode und Rust-Tests sind strikt nach Verzeichnissen getrennt: Sämtliche Tests, Testmodule, Fixtures und reinen Testhilfen liegen im Verzeichnis `tests/` der jeweiligen Crate, niemals unter `src/`. Das gilt ausdrücklich auch für Unit-Tests, abweichend von der üblichen Rust-Konvention. Externe Unit-Testmodule werden unter `#[cfg(test)]` per `#[path = "..."]` eingebunden; für Testhilfen im bestehenden Modulkontext ist `include!` erlaubt. Modulpfade und private Zugriffe erhalten, keine Produktivschnittstellen nur für Tests öffnen. In `src/` bleiben lediglich die Einbindungen und technisch notwendige Test-Hooks an Produktivtypen oder Ausführungspunkten, keine Testfälle oder Fixtures. Die 800-Codezeilen-Grenze gilt auch unter `tests/`.

- Vor jedem Push `python3 scripts/preflight.py --commit <zu-pushender-commit>` ausführen. Fehler reparieren und den neuen Commit erneut prüfen; keine Hooks mit `--no-verify` umgehen. Für den aktuellen Arbeitsstand: `python3 scripts/preflight.py`. Lokal und in CI laufen dieselben datenbankfreien Logiktests über dieses Skript. Keine Testdatenbanken oder Factory-Dienste starten, auch nicht in CI. Geschäftsentscheidungen aus Datenbankzugriffen herauslösen und direkt testen. Plattform-Builds und Release-Paketprüfungen bleiben zusätzlich in CI.

- keine unnötigen langlaufenden Tests starten. Insbesondere keine Testdatenbanken oder ähnliche Infrastruktur verwenden.

- keine unnötige Datensicherung. Backups nur auf expliziten Wunsch.

## Oberflächen

### Intent-Ansicht: vollständiger Verlauf ohne Nachladen

- Verbindlich für Desktop, Android und iOS: Beim Öffnen muss die Intent-Ansicht spätestens nach einer Sekunde vollständig geladen und benutzbar sein. Die Zeit umfasst Datenabruf, Aufbereitung und erste vollständige Darstellung, nicht nur den ersten Request.
- Solange der bestehende Verlauf geladen oder für die Darstellung vorbereitet wird, ausschließlich den Skeleton Loader der Ansicht zeigen. Keine Teilverläufe vorab veröffentlichen und keine nachträglich auftauchenden historischen Inhalte.
- Den gesamten vorhandenen Intent-Verlauf einschließlich aller Rollen und Läufe, Nachrichten, Tool Calls, Subagent-Aufrufe und -Rückmeldungen sowie Factory-Ereignisse laden. Nichts verstecken oder stillschweigend weglassen; unbekannte Inhalte notfalls als unveränderten Plaintext darstellen.
- Kein Lazy Loading historischer Inhalte: Weder Scrollen, Abschnittswahl noch zeitversetzte Polls dürfen fehlende Teile des bereits vorhandenen Verlaufs nachladen. Keine „Abschnitt öffnen“-Buttons. Neue Nachrichten laufender Sessions sind davon getrennte Live-Aktualisierungen.
- Serielle Archivseiten- und Einzelabfrageketten sind keine akzeptable Lösung. Vorhandene Daten und Projektmechanismen effizient nutzen; teure Aufbereitung unabhängig von Ansichtsrequests im Hintergrund durchführen. Ein länger sichtbarer Skeleton ersetzt die Ein-Sekunden-Anforderung nicht.
- Regressionstests sichern Vollständigkeit vor Veröffentlichung, Skeleton während des Ladens und fehlende scrollabhängige Archivabfragen ab. Die Ein-Sekunden-Grenze am vollständigen Lade- und Darstellungsweg messen; erst dann als erfüllt melden.
- Darstellung: Rollen-/Lauftrenner wie „------- Implementer Lauf 1 --------“; Subagent-Rückmeldungen mit bestehender getönter Fläche und linkem grün/türkisem Balken, ohne umlaufenden Rahmen. Orchestrator-Antworten mit `intent_title` und `required_mcps` lesbar formatieren, ohne Originaldaten zu verlieren. Abschlussstatus gemeinsam mit Modell, Dauer und tok/s in der Antwortfußzeile, niemals als alleinstehendes Icon in einer eigenen Zeile.

- Statusfarben gelten einheitlich auf Desktop, Android und iOS: Rot = Fehler, Lila = Nutzerinteraktion erforderlich (Antwort, Entscheidung, Freigabe oder Abnahme), Gelb = länger wartend, Grün = in Ordnung/bereit, Blau = arbeitet oder normales Warten. Intent-Warten wird gemäß `shared/intent-states.tsv` nach 1/5/15 Minuten gelb; Compaction-Abgleichen bleibt blau. Warten zeigt eine ruhende Uhr statt aktiver Agentenarbeit. Zeitbasis ist `state_changed_unix_ms`; Wiederholungen desselben Wartens setzen sie nicht zurück. Grau bleibt für inaktive/neutrale Zustände. Allgemeine Warnungen und Hinweise bleiben gelb; dekorative Akzente und native OpenCode-Inhalte bleiben unverändert. Status zusätzlich durch Text und passende Symbole vermitteln, nicht allein durch Farbe.
- Petrol kennzeichnet Factory-Herkunft (Prompts, automatische Factory-Blöcke und Übergaben), keine Nutzerinteraktion. Factory-Prompts erhalten den Balken links, Übergaben rechts. Native Übergabe-Toolaufrufe bleiben an ihrer ursprünglichen Stelle; der separate Übergabeblock folgt der Abschlussantwort.

- Die OpenCode Ansicht stellt die Daten des OpenCode Servers möglichst genauso dar wie das echte OpenCode.
- Es dürfen keine OpenCode Inhalte versteckt werden. Im Zweifel als Plaintext anzeigen.

## Technik

- Formatierung: `bash scripts/format.sh --check` wie in der CI, `--write` zum Formatieren. Rustfmt (Rust 1.98.0), Ruff 0.14.10 und ktfmt 0.58 verwenden. Generierte Dateien über ihren Generator aktualisieren.
- Weniger Codezeilen sind kein Selbstzweck. Redundante Logik, unnötige Verarbeitung und überflüssige Abstraktionen entfernen. Niemals Lesbarkeit, Verständlichkeit oder Testabdeckung für niedrigere LOC opfern. Keine verdichteten Einzeiler, manuell zusammengezogenen Anweisungen oder Formatter-Ausnahmen zum Einhalten der Zeilengrenze. Maßgeblich ist der automatisch formatierte Code.
- Das Projekt verwendet Rust Edition 2021
- Pro Datei sind maximal 800 Codezeilen erlaubt, unabhängig von der Programmiersprache. Leerzeilen und reine Kommentarzeilen zählen nicht mit. Größere Dateien müssen fachlich sinnvoll in kleinere Dateien aufgeteilt werden; die Grenze gilt auch für Testcode.
