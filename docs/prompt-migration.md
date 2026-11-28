# Review-Nachweis: Migration der eingebauten Prompts

**Ausgangsstand:** `8f352e94d468983ac273035e897873420eab9d1c` vor der Auslagerung.
Die Tabellen erfassen alle **47** übernommenen Markdown-Vorlagen. Die linke
Spalte verweist auf Zeilen in diesem Git-Stand, die mittlere auf die neue
Quelldatei und die rechte auf ihren Aufruf im migrierten Arbeitsstand. `store/`
steht in der linken Spalte für `crates/factoryd/src/store/`.

**Ausnahme beim Abgleich mit v0.1.52:** Der Hauptprompt für das Ergebnisreview
bleibt in [`validation::start`](../crates/factoryd/src/store/validation.rs#L318).
Seine Auslagerung würde eine lokale Änderung im selben Textblock überschneiden.
Die Zielversion des Reviewer-Prompts und die zugehörige Entscheidungslogik
bleiben unangetastet. Die drei getrennten Vorlagen für die Implementer-Nacharbeit
sind weiterhin Teil der Migration.

Um einen alten Text nachzuschlagen, beispielsweise den Routing-Prompt:

```sh
git show 8f352e94d468983ac273035e897873420eab9d1c:crates/factoryd/src/store/routing.rs | nl -ba | sed -n '518,553p'
```

## Zuordnung: Hauptprompts und Hinweise

| Bisherige Quelle und Zweck | Markdown | Neuer Aufruf |
| --- | --- | --- |
| `crates/factory-core/src/lib.rs:700` · Gesprächseröffnung | [discussion/opening.md](../prompts/discussion/opening.md) | [`DISCUSSION_INSTRUCTIONS`](../crates/factory-core/src/lib.rs#L701), [Vorspann](../crates/factoryd/src/store/manual_sessions.rs#L20) |
| `crates/factory-core/src/lib.rs:701` · Nur lesende Projektinspektion | [discussion/repository-inspection.md](../prompts/discussion/repository-inspection.md) | [`DISCUSSION_REPOSITORY_INSTRUCTIONS`](../crates/factory-core/src/lib.rs#L702), [Vorspann](../crates/factoryd/src/store/manual_sessions.rs#L20) |
| `store/scheduler.rs:1825,1827` · Diskussion neu öffnen | [discussion/restart.md](../prompts/discussion/restart.md) | [`scheduler.rs:1819`](../crates/factoryd/src/store/scheduler.rs#L1819) |
| `store/scheduler.rs:1823,1827` · Diskussion an Implementer übergeben | [implementer/discussion-handoff.md](../prompts/implementer/discussion-handoff.md) | [`scheduler.rs:1817`](../crates/factoryd/src/store/scheduler.rs#L1817) |
| `store/scheduler.rs:1726–1729` · Ticket ohne eigenen Prompt | [implementer/work-on-ticket.md](../prompts/implementer/work-on-ticket.md) | [`scheduler.rs:1723`](../crates/factoryd/src/store/scheduler.rs#L1723) |
| `store/scheduler.rs:1732–1733` · Aufgabe nur mit Anhängen | [implementer/attachment-task.md](../prompts/implementer/attachment-task.md) | [`scheduler.rs:1727`](../crates/factoryd/src/store/scheduler.rs#L1727) |
| `store/work.rs:760` · Ausführungsprofil und Arbeitsregeln | [implementer/worktree.md](../prompts/implementer/worktree.md) | [`work.rs:764`](../crates/factoryd/src/store/work.rs#L764) |
| `store/work.rs:756` · Runner übernimmt angeforderte Git-Schritte | [implementer/target-git-handoff.md](../prompts/implementer/target-git-handoff.md) | [`work.rs:760`](../crates/factoryd/src/store/work.rs#L760) |
| `store/work.rs:758` · Standard-Tag-Regel | [implementer/worktree-tag-policy.md](../prompts/implementer/worktree-tag-policy.md) | [`work.rs:762`](../crates/factoryd/src/store/work.rs#L762) |
| `store/work.rs:772–774` · Commit-Zusatz für Checkpoint-Worktree | [implementer/checkpoint-commit.md](../prompts/implementer/checkpoint-commit.md) | [`work.rs:780`](../crates/factoryd/src/store/work.rs#L780) |
| `store/routing.rs:518` · Aufgabenauswahl | [orchestrator/route-task.md](../prompts/orchestrator/route-task.md) | [`routing.rs:519`](../crates/factoryd/src/store/routing.rs#L519) |
| `store/routing.rs:534–538` · `wait`-/`defer`-Zusatz | [orchestrator/routing-decision-rules.md](../prompts/orchestrator/routing-decision-rules.md) | [`routing.rs:536`](../crates/factoryd/src/store/routing.rs#L536) |
| `store/routing.rs:542–550` · Dateinamen als Zusatz | [orchestrator/attachment-names.md](../prompts/orchestrator/attachment-names.md) | [`routing.rs:540`](../crates/factoryd/src/store/routing.rs#L540) |
| `store/routing.rs:121–122` · Frage und Nutzerantwort zum Intent | [orchestrator/routing-answer.md](../prompts/orchestrator/routing-answer.md) | [`routing.rs:121`](../crates/factoryd/src/store/routing.rs#L121) |
| `store/routing.rs:122` · Ersatzfrage ohne Titel | [orchestrator/routing-default-question.md](../prompts/orchestrator/routing-default-question.md) | [`routing.rs:123`](../crates/factoryd/src/store/routing.rs#L123) |
| `store/question_orchestrator.rs:283` · Berechtigungsprüfung | [orchestrator/evaluate-permission.md](../prompts/orchestrator/evaluate-permission.md) | [`question_orchestrator.rs:283`](../crates/factoryd/src/store/question_orchestrator.rs#L283) |
| `store/validation.rs:429` · Nacharbeit nach Gesprächsübergabe | [implementer/rework-current-goal.md](../prompts/implementer/rework-current-goal.md) | [`validation.rs:461`](../crates/factoryd/src/store/validation.rs#L461) |
| `store/validation.rs:431` · Nacharbeit am ursprünglichen Intent | [implementer/rework-original-intent.md](../prompts/implementer/rework-original-intent.md) | [`validation.rs:463`](../crates/factoryd/src/store/validation.rs#L463) |
| `store/validation.rs:444` · Gewählte Zielvariante und Review-Follow-up | [implementer/review-rework.md](../prompts/implementer/review-rework.md) | [`validation.rs:476`](../crates/factoryd/src/store/validation.rs#L476) |
| `store/memory.rs:152` · Beobachtungen extrahieren | [memorizer/extract-observations.md](../prompts/memorizer/extract-observations.md) | [`memory.rs:152`](../crates/factoryd/src/store/memory.rs#L152) |
| `store/supervisor.rs:195–200` · Sessionbewertung mit Wissensabschnitt, Konflikt- und Reallokationszusatz | [supervisor/evaluate-session.md](../prompts/supervisor/evaluate-session.md) | [`supervisor.rs:195`](../crates/factoryd/src/store/supervisor.rs#L195) |
| `store/work.rs:752` · Supervisor-Variante des Read-only-Zwecks | [supervisor/evaluation-purpose.md](../prompts/supervisor/evaluation-purpose.md) | [`work.rs:753`](../crates/factoryd/src/store/work.rs#L753) |
| `crates/factory-protocol/src/releases.rs:13` · Release-Agent einweisen | [release/configure.md](../prompts/release/configure.md) | [`AGENT_INSTRUCTIONS`](../crates/factory-protocol/src/releases.rs#L13), [Direct-Erstturn](../crates/factoryd/src/store/directs.rs#L234-L236) |

## Zuordnung: Recovery und Merge-Sonderfälle

| Bisherige Quelle und Zweck | Markdown | Neuer Aufruf |
| --- | --- | --- |
| `crates/factory-core/src/lib.rs:420` · Automatische Intent-Fortsetzung | [implementer/recover-intent.md](../prompts/implementer/recover-intent.md) | [`INTENT_RECOVERY_PROMPT`](../crates/factory-core/src/lib.rs#L421), [Queue-Aufruf](../crates/factoryd/src/store/tasks.rs#L857) |
| `store/tasks.rs:945` · Manueller Retry in derselben Session | [implementer/continue-failed-intent.md](../prompts/implementer/continue-failed-intent.md) | [`tasks.rs:945`](../crates/factoryd/src/store/tasks.rs#L945) |
| `store/tasks.rs:947–949` · Manueller Retry mit früherem Ergebnis | [implementer/retry-intent.md](../prompts/implementer/retry-intent.md) | [`tasks.rs:947`](../crates/factoryd/src/store/tasks.rs#L947) |
| `store/scheduler.rs:187–188` · Checkpoint nach Runner-Neustart | [implementer/recover-runner-reboot.md](../prompts/implementer/recover-runner-reboot.md) | [`scheduler.rs:187`](../crates/factoryd/src/store/scheduler.rs#L187) |
| `store/scheduler.rs:248–250` · Checkpoint nach gestoppter isolierter Ausführung | [implementer/recover-stopped-runtime.md](../prompts/implementer/recover-stopped-runtime.md) | [`scheduler.rs:247`](../crates/factoryd/src/store/scheduler.rs#L247) |
| `store/workspace_recovery.rs:402–405` · Separater Reparaturauftrag | [implementer/repair-workspace.md](../prompts/implementer/repair-workspace.md) | [`workspace_recovery.rs:402`](../crates/factoryd/src/store/workspace_recovery.rs#L402) |
| `store/workspace_recovery.rs:509` · Fehlgeschlagenen archivierten Intent diagnostizieren | [orchestrator/recover-failed-intent.md](../prompts/orchestrator/recover-failed-intent.md) | [`workspace_recovery.rs:508`](../crates/factoryd/src/store/workspace_recovery.rs#L508) |
| `store/workspace_recovery.rs:511` · Workspace-/Ziel-Git-Fehler diagnostizieren | [orchestrator/recover-workspace.md](../prompts/orchestrator/recover-workspace.md) | [`workspace_recovery.rs:510`](../crates/factoryd/src/store/workspace_recovery.rs#L510) |
| `store/workspace_recovery.rs:514` · `propose`-Vorspann | [orchestrator/recovery-approval.md](../prompts/orchestrator/recovery-approval.md) | [`workspace_recovery.rs:518`](../crates/factoryd/src/store/workspace_recovery.rs#L518) |
| `store/workspace_recovery.rs:515` · Bestätigung für Fortsetzung | [orchestrator/recovery-continuation-action.md](../prompts/orchestrator/recovery-continuation-action.md) | [`workspace_recovery.rs:514`](../crates/factoryd/src/store/workspace_recovery.rs#L514) |
| `store/workspace_recovery.rs:515` · Bestätigung für erneute Vorbereitung | [orchestrator/recovery-workspace-action.md](../prompts/orchestrator/recovery-workspace-action.md) | [`workspace_recovery.rs:516`](../crates/factoryd/src/store/workspace_recovery.rs#L516) |
| `store/workspace_recovery.rs:520–522` · Nutzerantwort nur als Evidenz | [orchestrator/recovery-clarification-answer.md](../prompts/orchestrator/recovery-clarification-answer.md) | [`workspace_recovery.rs:523`](../crates/factoryd/src/store/workspace_recovery.rs#L523) |
| `store/workspace_recovery.rs:524–526` · `clarify`-Zusatz ohne Nutzerantwort | [orchestrator/recovery-clarification-request.md](../prompts/orchestrator/recovery-clarification-request.md) | [`workspace_recovery.rs:525`](../crates/factoryd/src/store/workspace_recovery.rs#L525) |
| `store/merger.rs:122–135` · Erneute geprüfte Übernahme mit Diagnose | [merger/retry-reviewed-delivery.md](../prompts/merger/retry-reviewed-delivery.md) | [`merger.rs:125–128`](../crates/factoryd/src/store/merger.rs#L125-L128) |
| `store/merger.rs:145–147` · Snapshot- und Ziel-Ref als Nachtrag | [merger/reviewed-delivery-refs.md](../prompts/merger/reviewed-delivery-refs.md) | [`merger.rs:138–139`](../crates/factoryd/src/store/merger.rs#L138-L139) |
| `store/merger.rs:412–422` · Integrationskonflikt | [merger/resolve-conflict.md](../prompts/merger/resolve-conflict.md) | [`merger.rs:403–405`](../crates/factoryd/src/store/merger.rs#L403-L405) |

## Zuordnung: Gemeinsame Texte und Fallbacks

| Bisherige Quelle und Zweck | Markdown | Neuer Aufruf |
| --- | --- | --- |
| `store/work.rs:704` · Projektwissen mit Quellenhinweis und Anzahl ausgelassener Notizen | [shared/project-knowledge.md](../prompts/shared/project-knowledge.md) | [`work.rs:704`](../crates/factoryd/src/store/work.rs#L704) |
| `store/work.rs:752` · Standardzweck für interne Bewertungen | [shared/read-only-purpose.md](../prompts/shared/read-only-purpose.md) | [`work.rs:755`](../crates/factoryd/src/store/work.rs#L755) |
| `store/work.rs:753` · Wissensabschnitt und Read-only-Regeln | [shared/read-only-context.md](../prompts/shared/read-only-context.md) | [`work.rs:757`](../crates/factoryd/src/store/work.rs#L757) |
| `store/work.rs:765` · Historischer Checkpoint-Kontext | [shared/checkpoint-context.md](../prompts/shared/checkpoint-context.md) | [`work.rs:772`](../crates/factoryd/src/store/work.rs#L772) |
| `store/directs.rs:233` · Direct ohne Texteingabe | [shared/direct-attachments.md](../prompts/shared/direct-attachments.md) | [`directs.rs:233`](../crates/factoryd/src/store/directs.rs#L233) |
| `crates/factoryd/src/model_gateway.rs:314` · Ersatzanweisung für Responses-Anfragen | [shared/responses-instructions.md](../prompts/shared/responses-instructions.md) | [`model_gateway.rs:313–314`](../crates/factoryd/src/model_gateway.rs#L313-L314) |
| `crates/factory-runner/src/direct_intent_tool.js:16` · Agentenanweisung zum Intent-Tool | [shared/save-intent-tool.md](../prompts/shared/save-intent-tool.md) | [`managed_opencode.rs:276`](../crates/factory-runner/src/managed_opencode.rs#L276), [JS-Deskriptor](../crates/factory-runner/src/direct_intent_tool.js#L16) |
| `crates/factory-runner/src/direct_intent_tool.js:22` · Promptfeld des Intent-Tools | [shared/intent-brief-field.md](../prompts/shared/intent-brief-field.md) | [`managed_opencode.rs:277`](../crates/factory-runner/src/managed_opencode.rs#L277), [JS-Deskriptor](../crates/factory-runner/src/direct_intent_tool.js#L22) |

## Einbettung und unveränderte Zusammensetzung

- **Build und Betrieb:** Beide Arme von [`embedded_prompt!`](../crates/factory-core/src/prompts.rs#L18-L39) verwenden `include_str!` mit `CARGO_MANIFEST_DIR`. Das Template ist damit ein Compilezeit-String; zur Laufzeit läuft nur `format!` mit benannten Argumenten. Entfernt wird ausschließlich der abschließende Datei-Zeilenumbruch, nicht der von eingesetzten Werten. Die Dockerfiles kopieren `prompts/` nur in die Build-Stage ([Server](../deploy/Dockerfile#L1-L14), [Runner](../deploy/Dockerfile.runner#L1-L15)); die Runtime-Stages übernehmen das gebaute Binary, nicht den Ordner. Der Runner erzeugt das vorhandene Direct-Plugin `index.js` aus eingebettetem JS und JSON-kodierten eingebetteten Beschreibungen, nicht aus zur Laufzeit eingelesenen Markdown-Dateien.
- **Auftrag → Ausführungsprofil → Checkpoint:** [`work.rs:694–780`](../crates/factoryd/src/store/work.rs#L694-L780) benutzt dieselbe Wissensauswahl und dieselben Bedingungen für ungeänderte Weitergabe, Read-only- und Worktree-Prompts. Der Worktree erhält den Originalprompt, Toolchain, Start- und Testkommando, Wissen und die gewählte Git-Regel. Ein Checkpoint hängt weiterhin IDs, Commit und gespeicherten Kontext an; der Commit-Hinweis folgt nur im Checkpoint-Worktree. In der Diskussion bleiben beide festen Vorspannteile in gleicher Reihenfolge vor dem Nutzereingang; Neustart und Implementierungsübergabe übernehmen weiterhin Original-Intent und Gesprächsevidenz.
- **Routing und Reviewer:** [`routing.rs:518–547`](../crates/factoryd/src/store/routing.rs#L518-L547) setzt das gleiche Parallelitätslimit sowie Kandidaten- und Task-JSON ein. Entscheidungsregeln und gegebenenfalls Dateinamen werden weiterhin **nach** `enqueue_with_model` angehängt, also nach dessen Read-only-Zusatz. [Reviewer](../crates/factoryd/src/store/validation.rs#L338-L360), [Berechtigungsprüfung](../crates/factoryd/src/store/question_orchestrator.rs#L272-L283) und [Memorizer](../crates/factoryd/src/store/memory.rs#L146-L152) erstellen ihre Evidenz weiterhin an derselben Stelle. Review-Nacharbeit setzt weiterhin die gewählte Zielvariante vor das Follow-up.
- **Supervisor und Recovery:** Der [Supervisor](../crates/factoryd/src/store/supervisor.rs#L175-L196) kürzt das Evidenz-JSON weiterhin vor dem Wissensabschnitt; danach stehen wie zuvor Konflikt- und Reallokationsregeln. [Workspace-Recovery](../crates/factoryd/src/store/workspace_recovery.rs#L490-L529) wählt dieselben zwei Evidenzformen, stellt bei denselben Befehlsarten optional den `propose`-Text voran und hängt erst danach die passende Klärungsvariante an. Die in Server und Runner verglichene [Recovery-Konstante](../crates/factory-core/src/lib.rs#L421) behält ihren exakten Text ohne zusätzliches Zeilenende.
- **Merge, Direct und Gateway:** [`merger.rs`](../crates/factoryd/src/store/merger.rs#L125-L139) setzt maschinell ausgewertete Kopfzeilen in Rust unverändert vor den Text; Diagnose und Refs bleiben an derselben Position. Die [normale Konfliktvariante](../crates/factoryd/src/store/merger.rs#L403-L405) behält ebenso die Reihenfolge ihrer Marker. [Directs](../crates/factoryd/src/store/directs.rs#L233-L236) setzen den Attachment-Fallback nur bei leerem Text und den Release-Vorspann nur im ersten Turn ohne vorhandenen Vorspann. Das [Gateway](../crates/factoryd/src/model_gateway.rs#L313-L314) ersetzt keine bereits vorhandenen `instructions`.

Technische Merge-/Publikationskennungen, serialisierte Evidenz, gespeicherte
Wissensnotizen, Nutzertexte, Repo-Anweisungen und importierte Skills sind keine
ausgelagerten Rollenanweisungen. Der separate Python-Prototyp in
`spikes/opencode/managed_access/` ist nicht Bestandteil der produktiven Binaries.

## Prüfung für diesen Review

- Für jede Tabellenzeile wurde der alte Text aus dem angegebenen
  Git-Stand und Zeilenbereich gelesen. Der Vergleich löst Rust-String-Escapes
  und Zeilenfortsetzungen auf, fügt früher getrennte Fragmente in ihrer
  ursprünglichen Reihenfolge zusammen und vereinheitlicht nur die Schreibweise
  der Formatfelder. Nach Abzug des finalen Markdown-Dateizeilenumbruchs stimmen
  die festen Textbytes einschließlich Leerzeichen und Zeilenumbrüchen überein.
  Jede Datei hat genau einen produktiven Makro-Aufruf; die dynamischen Werte
  und ihre Reihenfolge sind über die verlinkten Aufrufstellen nachvollziehbar.
- **103 gezielte Tests bestanden:** Whitespace/Interpolation, Directs, Routing,
  Diskussion/Übergabe, Reviews, Supervisor, Projektwissen, Recovery, Merger
  und Runner-Publikation (einschließlich lokaler Checkout-Änderungen).

```sh
cargo +stable test --locked --offline -p factory-core prompts::tests
cargo +stable test --locked --offline -p factoryd --test tasks --test workspace_recovery --test archive --test knowledge --test directs
cargo +stable test --locked --offline -p factoryd --lib store::merger
cargo +stable test --locked --offline -p factory-runner --bin factory-runner publication::tests
```
