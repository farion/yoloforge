# Runner-Sollmodell: eigenständiges Ausführungsjournal

**Vorschlag, kein implementiertes oder migrationsfertiges Schema.**
Der frühere Ansatz mit 43 portablen Factory-Tabellen entfällt vollständig.
Der hier benannte Basisentwurf hat **40 lokale Tabellen**, ohne
Factory-Konfigurationsspiegel. Zusätzliche tatsächlich benötigte native
Vertragsvarianten sind noch abzugleichen; 40 ist keine garantierte finale DDL-Zahl.

## Verantwortungsgrenze

Die Factory plant, wählt Modelle/Skills/MCPs aus und besitzt Geschäftsstatus,
Projektkonfiguration, Freigaben, Intents und deren Historie.
Der Runner bekommt ein **konkret ausgewähltes Ausführungspaket**:

- genau die Eingaben, Flags und Modellwahl dieses Commands,
- die zugehörigen Workspace-/Git-/Review-/Checkpoint-Grundlagen,
- nur die verwendeten Skills, MCP-Definitionen und Dateien,
- die nachgewiesene Factory-/Runner-/Registrierungs-/Epoch-Identität.

Die Factory darf das Paket beim erneuten Abruf desselben Commands nicht
nachträglich ändern. Der Runner prüft Gleichheit/Vertragsversion beim Empfang.
Er übernimmt **keine** Factory-/Projekt-/Intent-Konfigurationshierarchie,
Rollenmodell-Kataloge, Projekte als Verwaltungsobjekte, Accounts, Credentials
oder globale Session-/Eventhistorien. Ein vollständiger zentraler Profilkatalog
ist zur Ausführung eines bereits ausgewählten Modells nicht erforderlich.

Ein lokal gespeicherter effektiver Eingabewert und seine Factory-seitige
Konfigurationsquelle liegen in unterschiedlichen Verantwortungsbereichen.
Das ist notwendige Offline-Übergabe, keine zusätzliche lokale Projektion:
**Das Eingabepaket hat lokal genau eine typisierte Repräsentation.**
Es wird nicht zusätzlich als vollständiger Record oder generischer Baum abgelegt.

Offline-Fortsetzung gilt nur innerhalb der bereits nachgewiesenen Autorisierung.
Das Journal erteilt keine neue Start-/Modell-/MCP-Freigabe. Fehlt eine notwendige
Serverfreigabe oder ist eine Lease abgelaufen, muss der Runner mit dem konkreten
Blocker und der Lösung „Factory verbinden/Freigabe erneuern“ melden statt
eigenmächtig auf andere Zugänge oder Defaults auszuweichen.

[UML-Kernausschnitt](runner-core.svg), [LAML-Quelle](runner-core.laml):
nur die wichtigsten Journalbeziehungen, ausdrücklich nicht alle 40 Tabellen.

## Lokaler Tabellenkatalog

Hier stehen Identitäten und wesentliche Attributgruppen. Vollständiges DDL,
Varianten-CHECKs, alle Indizes und der vollständige native Feldabgleich bleiben
vor einer Migration zu konkretisieren.

### A. Identität und konkret empfangene Eingaben — 11 Tabellen

| Tabelle | Identität und Inhalt | Warum dauerhaft? |
| --- | --- | --- |
| `runner_identity` | Singleton: Factory-Instanz, Serverbindung, Runner-ID | Kein Wiederverwenden eines Journals für eine andere Identität. |
| `commands` | Command-ID; externe Assignment-/Stream-/Registrierungs-/Epoch-Identität; Kind; Empfang/ACK-ID; ursprünglicher Serverstand; effektive skalare Agent-/Profilfelder; Fortschritts-/Recovery-Felder; Ergebnis-/Prompt-/Workspace-/Runtime-/Git-Ausführungs-Referenzen | Eingabegleichheit, Ownership und Wiederanlauf. Stets zum selben Command gehörende 1:1-Skalarfelder erhalten keine zusätzlichen Spiegel-/Headertabellen. |
| `workspace_specs` | ID; Projektidentität; Branch/Base; Setup-/Harness-Zuordnung; Checkpoint-Import; konkrete Git-Plan-Felder | Unveränderliche Ausführungsgrundlage, auf die Command, Workspace und Git-Vorgang zeigen. Kein Projekt-/Checkout-Versionskatalog. |
| `command_skills` | Command-ID, Position; repo/factory; Repo-Pfad oder Factory-Skill-ID/Version | Nur ausgewählte Skills. Geschlossener Union-Typ mit CHECKs; keine generischen Owner-/Wertfelder. None und explizit leere Repo-Auswahl bleiben am Command unterscheidbar. |
| `command_mcps` | Command-ID, Position; MCP-Input-ID | Auswahl dieses Eingabepakets; keine hier erneut kopierten Namen, Argumente oder Runner-Regeln. |
| `mcp_inputs` | ID; externe MCP-ID; konkrete Version/Fingerprint; Name; local/remote; all_runners | Eine unveränderliche tatsächlich empfangene MCP-Definition. Wiederverwendung durch weitere Commands über FK statt Vollkopie. Remote-Zugang über begrenzte Factory-Lease, keine lokale Credential-/OAuth-Kopie. |
| `mcp_arguments` | MCP-Input-ID, Argumentposition; Argument | Erforderliche geordnete Startargumente genau einer empfangenen Definition. |
| `mcp_runner_rules` | MCP-Input-ID, Runner-Identität; include/exclude; Position | Unveränderte empfangene Regel einschließlich all_runners/excluded_runners, nicht nachträglich aus einem globalen Katalog auflösen. |
| `prompts` | ID; Originaltext bzw. tatsächlich gesendeter Text; Quellenprompt-ID; Render-/Vertragsversion | Nutzereingabe, Factory-Anweisung und angereicherter gesendeter Prompt sind unterschiedliche Artefakte. Mehrere Verwendungen dürfen dieselbe vorhandene Prompt-ID referenzieren. Kein serialisiertes Fachobjekt als Ersatz. |
| `prompt_files` | Prompt-ID, Position; image/file; Datei-ID; Name; MIME | Verwendungsbezug einer tatsächlichen Datei, nicht weitere Bytekopie im Agent-Record. |
| `files` | ID; Inhaltsdigest; Umfang; tatsächliche Originalbytes; Zustand | Einzige lokale Bytehaltung für Dateianhänge/Artefakte. SQLite-BLOB-I/O erlaubt begrenztes Lesen ohne ganze Datei in Listen zu laden. Keine serialisierten Commands, Fragen oder Archivseiten in diesem BLOB. |

`commands` enthält die konkrete ausgewählte Rolle samt Modell, Toolchain,
Start-/Testkommando und Tokenizer/Budget. Es gibt lokal keine
`configuration_versions` oder `configuration_role_models`.
`mcp_inputs` ist kein vorab gespiegelter Factory-Katalog: Eine Definition wird
erst bei tatsächlichem Empfang benötigt und lokal genau einmal je nachgewiesener
unveränderlicher Version abgelegt. Gleiche MCP-ID bei abweichenden Argumenten
ist eine andere Version; Legacy-Versionen ohne Versions-ID benötigen einen
vollständigen Vergleich ihrer typisierten geordneten Inhalte.
Ein beobachtetes tatsächlich verwendetes Modell darf zusätzlich vorkommen,
wenn es fachlich von der angeforderten Auswahl abweicht; es wird als
Beobachtung benannt, nicht als zweiter veränderlicher Auswahlwert.

### B. Tatsächliche Ausführung und Nachweise — 12 Tabellen

| Tabelle | Identität und Inhalt | Warum dauerhaft? |
| --- | --- | --- |
| `results` | Ergebnis-ID; Command-ID; Herkunft; geschlossener Ergebnis-Kind; bekannte typisierte Skalarfelder oder FK auf Git-/Review-/Checkpoint-Vorgang; Report-Request-ID und Zustellzustand | Ein Ergebnisinhalt einmal, kein Vollobjekt in zusätzlicher Outbox. Unterschiedliche Server-/lokale Ergebnisse bleiben unterscheidbare Versionen; nicht ungefragt gleichsetzen. |
| `runtimes` | Runtime-ID; Registrierung; vollständige Container-ID/Startzeit; Daemon; Socket; Endpoint; Workspace-Identität | Konkrete Inkarnation für Reconcile und sichere Entfernung. Kein globaler Harness-/Registrierungskatalog. Importierte reine Removal-Beweise dürfen keine erfundenen Endpoint-Daten bekommen. |
| `repositories` | ID; Quelle; Branch; kanonischer Pfad; create_local/attempted/ready | Managed-Repository-Erstellung und deren Bindung statt internem binding.json als Schattenzustand. |
| `workspaces` | ID; Repository-ID; Workspace-Spec-ID; kanonischer Pfad/common_dir; beobachteter Commit/Branch; ready | Tatsächlicher Worktree ist nicht der erwartete Workspace-Plan. |
| `git_executions` | ID; scope_kind; entweder externe Command-ID oder Stream-ID+Epoch; Workspace-/Spec-ID; before/commit/tag/push destination/baseline/state | Wiederholung darf Commit, Tag und Ziel nicht neu erfinden. XOR-/Unique-Constraints statt kodiertem Textschlüssel. |
| `publication_operations` | ID; Command-/Review-Bezug; lokaler Publish- oder Hosting-Kind; ursprünglicher Snapshot; Parent/Kandidat; Preview-Commits; bekannter Hosting-Ziel-/Request-/Versuchs-/URL-Zustand | Vollständiger Recovery-Nachweis vor irreversiblen Aktionen. Keine JSON-Receipt-Datei neben der Datenbank. Die bekannten Varianten werden mit echten Spalten/CHECKs abgegrenzt. |
| `review_operations` | ID; Command-ID; konkrete Review-/Integrationseingabe; Repository; Test-Exitcode; Entfernung-Receipt-ID; Ergebnisartefakte | Gepinnte Prüfgrundlage und späterer Testnachweis, nicht neues Laden heutiger Review-Einstellungen. |
| `checkpoint_operations` | ID; Command-ID; Workspace; konkrete Origin-/Projekt-/Stream-/Profil-/Knowledge-Kontextfelder; committed_only; Verzeichnis; Parent/Tree/Commit; Artefakt-Datei-IDs | Checkpoint-Wiederanlauf. Das bisherige CheckpointSpec.context-JSON wird typisiert, nicht als TEXT übernommen. |
| `checkpoint_sources` | Checkpoint-ID, Position; externe Source-Command-ID | Geordnete Herkunft der tatsächlichen Checkpoint-Eingabe. |
| `checkpoint_intents` | Checkpoint-ID, Position; externe Intent-/Versionsidentität | Fachlicher Checkpoint-Kontext ohne zweite Intent-Datenbank. |
| `checkpoint_proofs` | Checkpoint-ID, Position; Removal-Receipt-ID | Bereits festgehaltener Entfernungsmessnachweis wird referenziert, nicht nochmals ausgeschrieben. |
| `operation_receipts` | ID; Request-ID; Command-ID; bekannter Kind; angeforderte Aktion/Revision; attempted; beobachteter Zustand; Runtime-/Nachweisfelder; Report-Zustand | Gemeinsame Journalhülle für die heute kleinen skalaren Container-, Removal-, Compaction-, Reset- und Runtime-Registrierungsquittungen. Kein offenes args/result-Dokument und keine beliebigen Key-Value-Zeilen. |

Die geschlossene Union in `operation_receipts` ersetzt mehrere gleichartige
kleine 1:1-Quittungstabellen. Anfragezustand und tatsächlich beobachteter
Zustand werden ausdrücklich unterschieden. Artfremde Felder müssen NULL sein,
Pflichtfelder je Kind gesetzt. Ein importierter Removal-Nachweis hat einen
eigenen bekannten Kind und eine interne ID; eine nicht vorhandene frühere
Request-ID wird nicht erfunden. Beherrscht eine neue Quittungsart diese bekannte
Struktur nicht, braucht sie ein Schema-/Vertragsupdate, keinen generischen Payload.

Für den heutigen Target-Git-Vertrag referenziert ein Command höchstens eine
solche Git-Ausführung, mehrere Commands dürfen sie referenzieren. Dafür genügt
der nullable FK `commands.git_execution_id`; eine zusätzliche n:m-Tabelle wäre
ohne einen belegten Mehrfachbedarf je Command unnötig.

### C. Prompt-Zustellung und tatsächlich offene Fragen — 7 Tabellen

| Tabelle | Identität und Inhalt | Warum dauerhaft? |
| --- | --- | --- |
| `prompt_deliveries` | ID; Command-ID; Prompt-ID; Native-Message-ID; Request-ID; Queue-Sequenz; Batch-Key; queue/steer; attempted/admitted/cleaned-Zeitpunkte | Reconcile nach unklarer Zustellung und Follow-up-/Input-Batch-Reihenfolge. Die Dateiliste hängt am Prompt, nicht nochmals an einer zweiten Batch-Vollkopie. |
| `question_versions` | ID; Command-ID; native Frage-ID; Kind; native Revision/Fingerprint; Session-Inkarnation; bekannte skalare Frage-/Permission-/Klärungsfelder | Nur konkret beobachtete/zu beantwortende Frageversionen. Bereits beantwortete veränderte Fragen bleiben von der früheren Quittung unterscheidbar. |
| `question_fields` | Frageversion-ID, Feld-ID/Position; Typ; Titel; Pflichtfeld | Konkrete Felder des unterstützten Formvertrags, keine beliebige JSON-Eigenschaft. |
| `question_options` | Feld-ID, Options-ID/Position; Wert/Label | Zulässige Auswahl genau dieses Feldes. Permission-Patterns sind entsprechend gekennzeichnete Optionen des bekannten Permission-Vertrags, keine neuen freien Payload-Schlüssel. |
| `question_answers` | ID; Frageversion-ID; Reply-/Delivery-Request-ID; beobachteter Zustand; reported/started/answered-Zeitpunkte; Permission-Entscheidung; Continuation-Prompt-ID | Antwort und ihre konkrete Zustellquittung werden nicht nochmals vollständig in einem allgemeinen Receipt gespeichert. |
| `answer_values` | Antwort-ID, Feld-ID, Position; passende Text-/Zahl-/Boolean-Spalten oder Options-FK | Nur Werte definierter Felder; Mehrfachauswahl relational mit Typ-/Optionsprüfung. |
| `question_observations` | Command-ID, Frageversion-ID; Position; Beobachtungsgeneration | Der zuletzt beobachtete Fragensatz, auch wenn eine Frage im neu gestarteten Harness fehlt. Keine Liste durch Wiederabfragen ersetzen. Noch nicht beobachtet und beobachtet leer unterscheiden sich am Command. |

Der Runner kann diese Objekte **nicht vollständig weglassen**:
`retain_waiting_questions()` bewahrt verlorene native Waiter über Neustarts
hinweg, und Antwortquittungen ermöglichen eine deterministische Fortsetzung.
Das ist belegter Recovery-Bedarf, kein Grund, den gesamten Factory-Fragenbestand
zu replizieren.

### D. Auszüge, unbestätigte Archivübertragung und Löschung — 10 Tabellen

| Tabelle | Identität und Inhalt | Warum dauerhaft? |
| --- | --- | --- |
| `session_observations` | ID; Command-ID; konkrete native Session; Revision; captured_at; Titel/Aktivität; older_omitted | Eigenständige tatsächlich aufgenommene Beobachtung. Unveränderte Beobachtungen werden nicht fortlaufend dupliziert. |
| `session_observation_messages` | Beobachtung-ID, Position; Nachrichtenversions-ID | Auszugszuordnung ohne nochmalige Textkopie. |
| `message_revisions` | ID; native Nachricht/Session; Revision/Fingerprint; capture_kind; bekannte Metadaten/Usage | Nur noch benötigte Auszüge und unbestätigte Archivseiten, kein lokales Vollarchiv aller Factory-Sessions. |
| `message_parts` | Nachrichtenversions-ID, Position; bekannter Part-Kind; Text oder Datei-/bekannte Tool-Referenz; truncated | Typisierter Nachrichteninhalt des unterstützten Adapters. Zusätzliche komplexe Tool-Verträge benötigen ausdrücklich eigene Tabellen/Spalten. |
| `archive_uploads` | ID; Command-ID; Revision; native/supplemental; capture-Zeit; next-Cursor; final_scan; confirmed; Retry-/Backfill-Felder | Die aktuelle unbestätigte Seite und der Fortschritt müssen nach Harness-Ausfall noch existieren. Nicht bloß den Cursor behalten. |
| `archive_upload_messages` | Upload-ID, Position; Nachrichtenversions-ID | Exakt dieselbe vorbereitete Seite nach verlorener Serverantwort wiederholen. |
| `archive_upload_files` | Upload-ID, Datei-ID/Position; Message-/Source-Revision; Name/MIME/URI; accepted_offset; state | Fortsetzen einer Originaldateiübertragung ohne weitere Bytekopie. |
| `input_purges` | Request-ID; externe Intent-/Runner-Identität; state; blocker; solution | Authentifiziertes Löschmanifest und wiederholbare Gesamtquittung. |
| `input_purge_commands` | Purge-ID, Command-Identität; konkrete Session-/Epoch-Identität; Position; may_have_session | Freigegebener eingefrorener Umfang, nicht aus aktueller Sessionzuordnung rekonstruieren. |
| `input_purge_verified_sessions` | Purge-ID, konkrete Session-Inkarnation; verified_at; Receipt-ID | Nur nachgewiesen geprüfte Sessions als bereits verifiziert behandeln. |

### Warum 40 und nicht wieder 9?

Das heutige `command_nodes` verbirgt Agent-Eingaben, weitere Prompts, Dateien,
mehrere Quittungsmengen, native Fragen und sogar eine vollständige unbestätigte
`ArchiveBatch`. Diese Inhalte verschwinden nicht dadurch, dass die Node-Tabelle
entfällt. Geordnete Listen und unabhängig wiederholbare Vorgänge benötigen echte
Zeilen/Relationen.

Gespart werden dagegen die ganze Konfigurationshierarchie, Factory-Rollenmodelle,
globale Skill-/MCP-Kataloge und administrative Session-/Projektspiegel sowie
unnötige skalare 1:1-Aufteilungen. Es werden bewusst **keine** Vorgänge wie
Fragen-Recovery oder unbestätigte Archivseiten gestrichen, nur um eine kleinere
Zahl nennen zu können.

## Vollständige Inhaltsabdeckung des heutigen Record

Diese Tabelle prüft Feldnamen und bezeichnet die fachliche Zielzuständigkeit.
Sie ist noch kein vollständiger Verlustfreiheitsbeweis sämtlicher Unterattribute.

| Record-Felder | Zieltabellen / Regel |
| --- | --- |
| `inputs_purged`, `recovery_required`, `target_git_started` | `commands`, `git_executions`: tatsächlicher Recovery-/Ausführungsstand. |
| `repository` | `repositories`, `workspaces`: Managed-Plan und tatsächliche Bindung. |
| `review` | `review_operations`: ReviewJob und nachgewiesene Test-/Removal-Evidenz. |
| `checkpoint` | `checkpoint_operations`, `checkpoint_sources`, `checkpoint_intents`, `checkpoint_proofs`: Plan, Originalkontext und Ergebnisartefakte. |
| `runtime_published` | `operation_receipts`: bestätigte Meldung der konkreten Runtime; keine zweite Binding-Vollkopie. |
| `removals`, `container_actions` | `operation_receipts`, `runtimes`: Request-gebundene Aktion und Nachweis. |
| `command` | `commands`, `workspace_specs`, `command_skills`, `command_mcps`, `mcp_inputs`, `mcp_arguments`, `mcp_runner_rules`, `prompts`, `prompt_files`: ausschließlich das konkrete Eingabepaket. |
| `ack_request`, `result_request` | `commands`, `results`: unveränderte Idempotenz-IDs. |
| `result` | `results`: ein Ergebnisinhalt, Zustellstatus am selben Ergebnis. Ein abweichendes command.result bleibt als andere Herkunft/Version erhalten. |
| `publication_notice` | `publication_operations`, `message_revisions`: konkrete strukturierte Veröffentlichungstatsache mit ursprünglichem Zeitpunkt; keine unabhängige Statusableitung aus Text. |
| `reported` | `results`: maßgeblicher Report-/Acknowledgement-Zustand, nicht zusätzlich am Header gespiegelt. |
| `draft_reset_verified` | `operation_receipts`: bekannte Reset-Verifikationsquittung. |
| `agent` | `commands`, `runtimes`, `workspaces`, `prompts`, `prompt_deliveries`: effektive Eingaben und tatsächlicher Fortschritt; siehe separate Unterfeldtabelle. |
| `excerpt` | `session_observations`, `session_observation_messages`, `message_revisions`, `message_parts`: vorhandene Auszüge als Auszüge erhalten. |
| `archive` | `archive_uploads`, `archive_upload_messages`, `archive_upload_files`, `files`, `operation_receipts`: siehe Unterfeldtabelle. |
| `compactions` | `operation_receipts`: ursprüngliche Compaction-Anfrage, attempted und später beobachteter Zustand. |
| `question_snapshot` | `question_versions`, `question_fields`, `question_options`, `question_observations`: None, leer und unverändert fehlende offene Fragen bleiben unterscheidbar. |
| `replies` | `question_answers`, `answer_values`, `prompts`: Antwortinhalt und konkretes Zustell-/Continuation-Protokoll. |

## Unterfelder: Agent Execution

| Execution-Felder | Zieltabellen / Regel |
| --- | --- |
| `model` | `commands`: tatsächlich beobachtete Modellwahl, nicht globaler Rollenmodell-Katalog. |
| `runtime` | `runtimes`: unveränderliche Inkarnation mit Socket-/Daemon-/Startidentität. |
| `workspace`, `endpoint` | `workspaces`, `runtimes`, `commands`: konkret gebundene tatsächliche Umgebung. |
| `session_attempted`, `interrupt_attempted`, `previous_assistant`, `mcp_retry_after_ms`, `remote_mcp_registration`, `idle_without_result_since_ms` | `commands`, `operation_receipts`: scalarer Ausführungs-/Leasestatus am einzigen lokalen Command. |
| `legacy_idle_result_fingerprint` | `commands`: historische Beobachtungsevidenz als Absent/Null/64-Hex-Digest, getrennt durch Präsenzmarker und typisierte Digest-Spalte; weder normalisieren noch als JSON-Dokument speichern. |
| `prompt_attempted`, `queued_prompt`, `queued_input_prompt`, `input_prompt`, `input_batches`, `inputs_cleaned`, `input_cleanup_after_ms` | `prompt_deliveries`, `prompts`, `prompt_files`: ursprüngliche und Follow-up-Zustellung mit Originaltext, Request-/Message-/Batch-Identität und Cleanup-Zeit; kein zusätzlich gepflegter Flagspiegel. |

## Unterfelder: empfangener RunnerCommand

| RunnerCommand-Felder | Zieltabellen / Regel |
| --- | --- |
| `id`, `intent_key`, `stream_id`, `runner_id`, `ownership_epoch`, `kind`, `state`, `created_unix_ms` | `commands`: unveränderte externe Eingabeidentität und ursprünglicher Serverstand. Die maßgebliche lokale Zustandsmaschine ist davon ausdrücklich zu unterscheiden. |
| `workspace_spec` | `workspace_specs`: exakt empfangene unveränderliche Grundlage; nicht durch heutigen Workspace ersetzen. |
| `agent_spec` | `commands`, `command_skills`, `command_mcps`, `mcp_inputs`, `mcp_arguments`, `mcp_runner_rules`, `prompts`, `prompt_files`: siehe AgentSpec-Feldzuordnung. |
| `agent_progress` | `commands`: vom Server empfangene Fortschrittsbeobachtung mit Herkunft; nicht ungefragt mit neuerer eigener Beobachtung überschreiben. |
| `result` | `results`: vom Server empfangenes Ergebnis mit Herkunft; bei Abweichung vom lokalen Ergebnis nicht verwerfen. |

## Unterfelder: empfangener AgentSpec

| AgentSpec-Felder | Zieltabellen / Regel |
| --- | --- |
| `factory_handoff`, `discussion`, `manual_turn`, `defer_publication`, `role`, `read_only`, `review_of`, `review_source`, `continuation` | `commands`: konkrete Flags und externe Review-/Continuation-Identitäten dieses Commands. |
| `user_prompt`, `prompt` | `prompts`: optionale Originaleingabe und tatsächlich empfangene Factory-Anweisung getrennt referenzieren. None und explizit leer sind verschieden. |
| `repo_skills`, `factory_skills` | `command_skills`: nur diese Auswahl, einschließlich None/leer-Modus und exakter Versionen. |
| `local_mcps`, `remote_mcps` | `command_mcps`, `mcp_inputs`, `mcp_arguments`, `mcp_runner_rules`: nur diese Definitionen/Revisionen und Reihenfolgen. |
| `files`, `images` | `prompt_files`, `files`: Verwendungsmetadaten und Originalbytes, keine zweite Base64-Kopie. |
| `profile` | `commands`: konkrete Profilskalare; keine Rollenmodell- oder Konfigurationshierarchie. |

## Unterfelder: Archive Cursor

| Cursor-Felder | Zieltabellen / Regel |
| --- | --- |
| `native_archived` | `operation_receipts`: bestätigte native Archivierungsaktion, nicht bloß abgeschlossener Upload. |
| `blobs` | `archive_upload_files`, `files`: tatsächliche Originaldatei und bestätigter Offset. |
| `supplement_scan_complete`, `supplement_after` | `archive_uploads`: eigener Supplemental-Durchlauf und sein Cursor. |
| `retry_after_ms`, `backfill_failures`, `backfill_error` | `archive_uploads`: tatsächliche Retry-/Fehlerzustände. |
| `revision`, `next`, `final_scan`, `native_final_page_queued`, `finished` | `archive_uploads`: vorbereitete/akzeptierte Revisionen und Abschlusszustand getrennt nachweisen. |
| `pending` | `archive_uploads`, `archive_upload_messages`, `message_revisions`, `message_parts`: vollständige **typisierte** unbestätigte Seite, nicht nur Hash oder Cursor. |

## Nachgewiesene zusätzliche Ablagen außerhalb der neun heutigen Tabellen

Die Bestandsanalyse muss auch interne JSON-Seitendateien erfassen:

- Seit Journal 14 liest `managed.rs` Repository-Bindungen relational aus
  `repositories`; `binding.json` wird ausschließlich bei der Altbestandsmigration
  geprüft und unverändert erhalten. Neue Bindungen erzeugen keine Seitendatei.
- `hosting.rs` persistiert Push-/PR-Erstellungs-Quittungen als JSON-Datei.
- `checkpoint.rs` erstellt ein JSON-Manifest mit fachlichem Kontext;
  `CheckpointSpec.context` ist bereits im Transport ein JSON-kodierter String.

Diese Strukturen werden nicht als neue unsichtbare Speicherorte akzeptiert.
Repository-Bindung → `repositories`, Hosting-Quittung →
`publication_operations`, Checkpoint-Kontext → bekannte Spalten und
Beziehungszeilen der Checkpoint-Tabellen.
Ein JSON-Manifest darf bei Bedarf als ausdrücklich definierter Transport-/Export
erzeugt werden; es ist keine zusätzliche interne Wiederanlaufautorität.
Originale benutzerseitige JSON-Dateien in einem Repository sind davon zu
unterscheiden: Ihre Bytes dürfen nicht als Vorwand für interne Objektablagen
benutzt werden.

## Integrität, Empfang und Wiederanlauf

1. Command, alle Eingabezeilen und ACK-ID werden **in einer Transaktion**
   geschrieben. Erst danach wird Empfang bestätigt.
2. Derselbe Command mit verändertem Paket ist ein Konflikt. Fehlende lokale
   Historie bei bereits akzeptierter Arbeit führt zu Recovery, nicht zu Replay.
3. Vor externen Writes wird attempted mit stabiler Request-/Message-/Zielidentität
   committed. Nach unklarem Ausgang zunächst nur lesen und abgleichen.
4. Irreversible Git-, Publish-, Container- und Form-Antworten haben ihren
   ausdrücklichen jeweiligen Recovery-Vertrag; ein allgemeines retry=true reicht
   nicht.
5. Ein Ergebnis und sein Report-Zustand werden gemeinsam aktualisiert;
   keine vollständige Ergebnis-Vollkopie in einer zweiten Outbox.
6. Nur benötigte Seiten und Details laden. SQL-Filter/Cursor/LIMIT gelten auch
   für Replay-Kandidaten, Fragen, Uploads und lokale Historie.
7. Versions-, Ownership- und Löschschutzprüfungen bleiben verpflichtend.
   Lokale FKs gelten nur für lokal vorhandene Entitäten; externe IDs werden
   niemals auf fingierte lokale Eltern umgebogen.

## Noch offene Freigabe-/Abgleichpunkte

- Vollständige Attribute aller Review-/Checkpoint-/Antwort-/nativen Part-Varianten,
  einschließlich dynamischer Tools, ohne generische Payload-Tabelle.
- Vergleich der bereits vorhandenen Header-Projektionen mit `command_nodes`;
  Konflikte dürfen nicht still auf einen beliebigen „Gewinner“ reduziert werden.
- Übernahme der Seitendateien, laufender Uploads, exakter Zeit-/Zahlbereiche,
  None/leer-Unterschiede und alter Request-/Message-IDs.
- Konkretes Wire-V2-Paket einschließlich der effektiven lokalen Skill-/MCP-/Modell-
  Grundlagen. Die Factory plant weiter, der Runner entscheidet diese Auswahl
  nicht nach einem Neustart neu.
- Isolierte Testdatenbanken sind inzwischen ausdrücklich freigegeben.
  Ergebnisse der Datenbank-/Crash-/Replay-Tests stehen im
  [Umsetzungsstand](implementation.md).

Die beigefügten statischen Tests prüfen Katalog- und Feldabdeckung, **nicht**
die noch nicht implementierte Migration oder die Vollständigkeit beliebiger
nativer Verträge.
