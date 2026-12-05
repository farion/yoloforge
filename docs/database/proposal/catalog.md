# Zieltabellen – Basisentwurf

Dies ist ein **fachlich-logischer Katalog**, kein ausführbares DDL.
Die Attribute nennen Identität und wichtige Beziehungen, nicht bereits jedes
Bestandsfeld. Nicht angegebene Nullbarkeit, Indizes und Migrationskonversionen
sind damit nicht freigegeben. Keine vorhandene Information darf beim späteren
Feldabgleich allein deshalb entfallen, weil sie hier nicht ausgeschrieben ist.

`*_id` bezeichnet einen konkreten FK, soweit das Ziel innerhalb derselben
Datenbank liegt. Ein aktueller Zeiger darf auf eine unveränderliche Version
zeigen; historische Verwendungen zeigen niemals ungeprüft auf „latest“.

## Factory

### A. Identität, Projekte und Checkouts

| Tabelle | Schlüssel / wesentliche Attribute | Zuständigkeit |
| --- | --- | --- |
| `projects` | id; current_version_id; deleted_at | Dauerhafte Projektidentität und aktueller Versionszeiger. |
| `project_versions` | id; project_id; revision; configuration_id; name; repository; base_branch; logo_file_id | Unveränderliche fachliche Projektkonfiguration. UQ(project_id, revision). |
| `project_keys` | key; project_id; valid_from; retired_at | Aktuelle und historische Ticketpräfixe; kein Umschreiben alter Referenzen. |
| `project_counters` | project_id; last_allocated_number | Transaktionale Nummernvergabe, kein MAX-Scan im Schreibpfad. |
| `runners` | id; name; retired_at | Runner-Identität, unabhängig von Verbindungs- und Gerätewechseln. |
| `runner_registrations` | id; runner_id; boot_id; registered_at; revoked_at | Eindeutige Registrierungs-/Boot-Inkarnation. |
| `devices` | id; owner_key; role; runner_id; token_hash; revoked_at | Authentifizierte Zugänge; keine implizite neue Benutzerverwaltung. |
| `project_checkouts` | id; project_id; runner_id; purpose; current_version_id | Expliziter Source-/Mirror-/Target-Checkout, UQ mit bekanntem Zweck. |
| `checkout_versions` | id; checkout_id; revision; repository_path; registration_id; harness_enabled | Gepinnte Checkout-Konfiguration; nicht der aktuelle lokale Worktree-Zustand. |
| `factory_configuration` | singleton_id; current_configuration_id | Aktueller Factory-Default, genau eine Root-Zeile. |

### B. Wiederverwendbare Konfiguration und Integrationen

| Tabelle | Schlüssel / wesentliche Attribute | Zuständigkeit |
| --- | --- | --- |
| `configuration_versions` | id; created_at; toolchain; start_command; test_command; tokenizer; knowledge_budget; Auswahlmodi | Unveränderliche skalare Einstellungen; kein aufgelöstes zweites Vollprofil. |
| `configuration_role_models` | configuration_id, role; selection_mode; access_version_id; model_id | Eindeutige Rollenwahl, FK auf konkrete freigegebene Modellkombination. |
| `model_accesses` | id; current_version_id; revoked_at | Modellzugangsidentität und aktuelle Sperre. |
| `model_access_versions` | id; access_id; revision; name; credential_reference_id | Historische Definition eines Zugangs. |
| `model_access_models` | access_version_id, model_id; transport | Verfügbare Modelle/Transporte einer konkreten Zugangsversion. |
| `credential_references` | id; credential_handle; created_at; revoked_at | Konkreter Verweis auf vorhandene geschützte Credential-Verwaltung, keine Token-Kopien in Fachobjekten. |
| `credential_cleanup_jobs` | credential_reference_id; requested_at; state | Wiederaufnehmbare Bereinigung freigegebener Credential-Referenzen. |
| `model_auth_attempts` | id; access_id; state; started_at; completed_at; resulting_access_version_id | OAuth-/Verbindungsversuch mit typisiertem Ausgang. |
| `skills` | id; current_version_id; retired_at | Factory-Skill-Identität. |
| `skill_versions` | id; skill_id; version; name; description | Unveränderliche Skill-Version. |
| `skill_files` | skill_version_id, path; file_object_id; position | Versionsgebundene Datei-Zuordnung statt erneut gespeicherter Dateiinhalte. |
| `configuration_repo_skills` | configuration_id, position; repository_relative_path | Repo-Skill-Auswahl; tatsächlicher Inhalt ergibt sich aus dem gepinnten Checkout/Commit. |
| `configuration_factory_skills` | configuration_id, position; skill_version_id | Auswahl konkreter Factory-Skill-Versionen. |
| `mcp_endpoints` | id; kind; current_version_id; retired_at | Identität eines lokalen oder entfernten MCPs. |
| `mcp_versions` | id; endpoint_id; revision; name | Gemeinsame unveränderliche MCP-Versionsidentität. |
| `local_mcp_versions` | version_id; all_runners | Lokaler Untertyp; genau ein zum Endpoint-Kind passender Untertyp. |
| `local_mcp_arguments` | local_version_id, position; argument | Geordnete Startargumente genau einer MCP-Version. |
| `local_mcp_runner_rules` | local_version_id, runner_id; rule_kind; position | Einschluss/Ausschluss auf Runnern, keine je Command kopierte Liste. |
| `remote_mcp_versions` | version_id; url; auth_kind; credential_reference_id; bekannte OAuth-Felder | Entfernter Untertyp; keine JSON-Authkonfiguration. |
| `configuration_mcps` | configuration_id, position; mcp_version_id; required | Gepinnte MCP-Auswahl für eine Konfiguration. |
| `project_mcp_permissions` | project_id, endpoint_id; allowed; changed_at | Aktuelle Berechtigung, unabhängig von historischen Konfigurationsversionen. |

### C. Intents, Sessions und Ausführungseingaben

| Tabelle | Schlüssel / wesentliche Attribute | Zuständigkeit |
| --- | --- | --- |
| `intents` | id; current_version_id; state; created_at; deleted_at | Fachlicher Intent und maßgeblicher aktueller Geschäftsstatus. |
| `intent_versions` | id; intent_id; revision; project_id; instruction_id; selection_configuration_id; title; description; acceptance_criteria; priority | Unveränderliche Inhalte/Auswahl, einschließlich historischer Projektzuordnung. |
| `intent_dependencies` | intent_version_id, dependency_intent_id; position | Versionierte fachliche Abhängigkeiten. |
| `streams` | id; project_id; goal; branch; state; current_checkpoint_id | Arbeits-/Checkout-Kontext, keine Session-Kopie. |
| `stream_assignments` | id; stream_id; registration_id; epoch; assigned_at; released_at | Autoritative Eigentumszuweisung; höchstens eine offene je Stream. |
| `intent_stream_memberships` | intent_id, stream_id, joined_at; position; released_at | Historische Mitgliedschaft mit expliziter aktueller Zuordnung statt zwei paralleler Zuordnungstabellen. |
| `sessions` | id; project_id; stream_id; kind; state; handoff_mode; queue_sealed_at; bekannte Supervisor-Policy-/Fortschrittsfelder | Arbeits-, Direct-, Release-Agent- und Steuerungs-Sessions. |
| `session_turns` | id; session_id; position; instruction_id; execution_context_id; planning_state; steering_mode; next_attempt_at | Vorgemerkte Eingabe; keine vollständige Deferred-Command-Kopie. |
| `session_intent_links` | session_id, intent_id; purpose; linked_at; released_at | Konkrete Aufbewahrungs-/Nutzungsbezüge zwischen Session und Intent. |
| `instructions` | id; body_utf8; authored_at; author_device_id | Originale fachliche Eingabe; BYTEA nur bei notwendigem verlustfreiem UTF-8/NUL-Codec, kein serialisiertes Objekt. |
| `instruction_attachments` | instruction_id, position; kind; file_object_id; name; mime | Reihenfolge und Metadaten einer Dateiverwendung. |
| `execution_contexts` | id; factory_configuration_id; project_version_id; intent_version_id; created_at | Unveränderliche Referenzen auf die zum Queueing gültigen Grundlagen. Intent-Version bei eigenständiger Direct-Arbeit optional. |
| `workspace_plans` | id; checkout_version_id; branch; checkpoint_id; git_plan_id | Erwartete Ausführungsgrundlage, nicht der nachträglich beobachtete Workspace. |
| `git_plans` | id; resume; commit_requested; commit_message; tag_kind; tag_name; push_requested; remote | Fachlich typisierter Git-Plan mit Varianten-CHECKs. |
| `prompt_renderings` | id; instruction_id; execution_context_id; renderer_version; rendered_text | Exakt gesendeter Prompt als unveränderliches fachliches Artefakt. |
| `commands` | id; assignment_id; kind; state; retry_of_id; accepted_result_id; created_at | Ein ausführbarer Auftrag und seine einzige aktuelle Zustandsautorität. |
| `agent_commands` | command_id; turn_id; role; prompt_rendering_id; workspace_plan_id | Agent-spezifische Eingabe; Instruction/Kontext über Turn, keine wiederholten Listen. |
| `workspace_commands` | command_id; workspace_plan_id | Workspace-Vorbereitung als Command-Untertyp. |
| `review_commands` | command_id; review_id | Konkrete Review-/Integrationsanweisung. |
| `git_commands` | command_id; git_plan_id; workspace_plan_id | Git-Ausführung als Command-Untertyp. |
| `checkpoint_commands` | command_id; checkpoint_id; committed_only | Checkpoint-Erstellung/-Übertragung als Command-Untertyp. |
| `command_dependencies` | command_id, predecessor_command_id; requirement | Explizite Ausführungsreihenfolge ohne generische Workflow-Payload. |

### D. Ergebnisse, Nachweise und Wissen

| Tabelle | Schlüssel / wesentliche Attribute | Zuständigkeit |
| --- | --- | --- |
| `execution_results` | id; command_id; kind; received_at; bekannte typisierte Ergebnisfelder | Unveränderliche Ergebnisversion mit vollständigen Varianten-CHECKs; keine generische Payload. |
| `runtime_instances` | id; registration_id; container_id; daemon_id; started_at | Konkrete Runtime-Inkarnation, nicht nur wiederverwendbare Container-ID. |
| `command_runtime_bindings` | id; command_id; runtime_instance_id; harness_instance_id; session_binding_id; actual_workspace_path; bound_at | Unveränderliche tatsächlich beobachtete Ausführungsbindung. |
| `termination_requests` | id; runtime_binding_id; request_id; reason; state; result_id; removal_proof_id | Stoppauftrag mit Verweisen auf die ursprünglichen Beweise, keine Ergebnis-/Binding-Kopie. |
| `removal_proofs` | id; runtime_instance_id; observed_at; observer_registration_id | Unveränderlicher Entfernungsmessnachweis. |
| `checkpoints` | id; source_command_id; file_object_id; origin_checkout_version_id; predecessor_id; commit_oid; tree_oid; context_id | Checkpoint-Identität, Herkunft und Artefakt. |
| `checkpoint_sources` | checkpoint_id, source_command_id; position | Zugehörige Ausführungen. |
| `checkpoint_context_intents` | checkpoint_id, intent_version_id; position | Exakte fachliche Intent-Versionen im Checkpoint-Kontext. |
| `reviews` | id; source_command_id; checkpoint_id; target_checkout_version_id; target_commit; accepted_result_id | Review-Vorgang und unveränderliche Prüfgrundlage. |
| `validations` | id; intent_version_id; source_command_id; review_id; rework_command_id; state | Validierung/Rework mit eindeutigem fachlichem Geltungsbereich. |
| `publication_attempts` | id; command_id; checkout_version_id; expected_parent; candidate_commit; remote; state; proof_result_id | Strukturierter Publish-/Integrationsversuch, nicht aus Textpräfixen abgeleitet. |
| `hosted_reviews` | publication_attempt_id; hosting_repository; external_number; url | Externer PR-/Review-Bezug. |
| `knowledge_notes` | id; project_id; current_version_id; retired_at | Wissensidentität und Lebenszyklus. |
| `knowledge_versions` | id; note_id; revision; predecessor_id; source_command_id; title; content; priority; branch | Unveränderlicher Wissensinhalt; umgekehrte Nachfolgerbeziehung wird nicht nochmals gepflegt. |
| `knowledge_context_items` | execution_context_id, knowledge_version_id; position | Tatsächlich verwendetes Wissen, keine nachträglich wechselnden Notizinhalte. |

### E. Orchestrierung, Steuerung und Löschung

| Tabelle | Schlüssel / wesentliche Attribute | Zuständigkeit |
| --- | --- | --- |
| `scheduler_policies` | project_id; revision; enabled; max_parallel; token_limits | Aktuelle fachliche Scheduling-/Budget-Regeln mit expliziter Revision. |
| `scheduler_runner_permissions` | project_id, runner_id; position | Zulässige automatische Runner. |
| `intent_evaluations` | id; intent_version_id; purpose; command_id; state; next_attempt_at; attempts; bekannte Entscheidungsfelder | Routing und Titelgenerierung, getrennte Zeilen über purpose statt gleicher Tabellenfamilien. |
| `intent_evaluation_candidates` | evaluation_id, position; command_id | Gepinnte Kandidaten einer konkreten Evaluation. |
| `question_evaluations` | id; question_revision_id; command_id; request_id; outcome | Orchestrator-Bearbeitung einer konkreten Frage, nicht mit Intent-Routing gleichsetzen. |
| `supervisor_evaluations` | id; policy_revision; target_runtime_binding_id; command_id; state; bekannte Entscheidungsfelder | Supervisor-Entscheidung mit identifiziertem Ziel und Policy-Stand. |
| `memory_evaluations` | id; source_command_id; command_id; outcome; knowledge_version_id | Auswertung zur Wissensgewinnung. |
| `memory_evaluation_candidates` | evaluation_id, position; knowledge_version_id | Wissensstände statt gleichzeitigem note_id/expected_revision-Spiegel. |
| `session_control_requests` | id; session_id; action; state; previous_request_id; blocker; solution | Pause, Resume, Handoff und manuelle Übernahme mit bekannten Varianten. |
| `session_compactions` | id; session_binding_id; request_id; message_id; reason; state; summary | Compaction ist ein eigener, wiederaufnehmbarer Vorgang. |
| `session_closures` | id; session_id; last_command_id; request_id; reason; closed_at | Historischer Session-Abschluss. |
| `draft_reset_requests` | id; intent_id; session_id; request_id; state | Zurücksetzen unter Wahrung laufender Arbeit und Eigentumsgrenzen. |
| `draft_reset_commands` | reset_id, command_id; position | Betroffene Commands statt erneut kopierter Ausführungsdaten. |
| `workspace_recoveries` | id; failed_command_id; controller_command_id; repair_intent_id; state | Fachlicher Recovery-Vorgang. |
| `intent_input_references` | intent_id, command_id; source_turn_id; retained_until | Historische Nutzungs-/Löschschutzbeziehung. |
| `input_purge_requests` | id; intent_id; requested_at; state; blocker; solution; phase; cursor | Freigegebener, wiederaufnehmbarer Löschauftrag. |
| `input_purge_commands` | purge_id, command_id; session_binding_id; position | Eingefrorener Löschumfang, nicht identisch mit dauerhaften Aufbewahrungsbezügen. |
| `input_purge_jobs` | id; purge_id; registration_id; state; checked_at; blocker | Eigentümergebundener Runner-Teilauftrag. |
| `input_purge_job_commands` | job_id, command_id; position; may_have_session | Auszulieferndes Manifest; ausführungsbezogene Identität über die gepinnten Beziehungen. |

### F. Native Kommunikation und Archiv

| Tabelle | Schlüssel / wesentliche Attribute | Zuständigkeit |
| --- | --- | --- |
| `harness_instances` | id; registration_id; daemon_id; endpoint; native_contract_version | Identität der tatsächlich verwendeten OpenCode-/Harness-Instanz. |
| `session_bindings` | id; session_id; harness_instance_id; native_session_id; bound_at | Unveränderliche Bindung eines fachlichen Chats an eine native Session. |
| `messages` | id; session_binding_id; native_message_id; current_revision_id | Native Nachrichtenidentität; UQ innerhalb der tatsächlichen Instanz/Session. |
| `message_revisions` | id; message_id; native_revision; fingerprint; captured_at; capture_kind; type; completed; provider; model; Token-/Kostenfelder | Kanonischer Nachrichtenstand; vollständige Native-Aufnahme und historischer Auszug bleiben unterscheidbar. |
| `message_parts` | id; revision_id; position; kind; text_utf8; file_object_id; tool_call_id; truncated | Geschlossene Part-Varianten mit XOR-CHECKs; keine beliebige native Property-Map. |
| `session_observations` | id; session_binding_id; native_revision; captured_at; title; activity; older_omitted | Eigenständige historische Session-Beobachtung; ein Auszug ist kein Ersatz für ein vollständiges Archiv. |
| `session_observation_messages` | observation_id, position; message_revision_id | Zugehörige konkret beobachtete Nachrichten-/Auszugsversionen. |
| `tool_calls` | id; message_part_id; tool_kind; tool_contract_version; native_call_id | Identität eines bekannten Tool-Aufrufs; passender konkreter Parametertyp erforderlich. |
| `tool_runs` | id; call_id; state; started_at; finished_at; output_text; exit_code | Native Ausführung und typisierte gemeinsame Ergebnisfelder, kein serialisiertes Ergebnisobjekt. |
| `tool_file_operations` | call_id; operation; path; encoding; offset; limit | Bekannte Dateioperation mit konkreten Parametern. |
| `tool_shell_operations` | call_id; executable; command_text; workdir; timeout_ms | Bekannte Shell-Operation; weitere Vertragsfelder müssen explizit ergänzt werden. |
| `tool_patch_operations` | call_id; format; source_path; target_path | Bekannte Patch-Operation. |
| `tool_patch_hunks` | patch_call_id, position; old_start; new_start | Strukturierter Patch-Hunk. |
| `tool_patch_lines` | patch_call_id, hunk_position, position; change_kind; text | Geordnete Patch-Zeilen. |
| `questions` | id; source_command_id; current_revision_id; kind; state | Fachliche Frage mit eindeutiger Zustandsautorität. |
| `question_revisions` | id; question_id; revision; external_id; session_binding_id; title; description; permission_action; bekannte Intent-/Klärungsbezüge | Typisierter unveränderlicher Frage-/Permission-Inhalt. |
| `question_fields` | id; revision_id; position; key; label; kind; required | Konkretes Formularfeld, keine beliebige Payload-Eigenschaft. |
| `question_options` | id; field_id; position; label; value | Zulässige Auswahl eines konkreten Feldes. |
| `question_answers` | id; question_revision_id; request_id; decision; created_at | Historische Antwort bzw. Permission-Entscheidung auf eine exakte Frageversion. |
| `question_answer_values` | answer_id, field_id; Text-/Zahl-/Boolean-Spalten | Genau zum Feldtyp passender skalarer Antwortwert. |
| `answer_selections` | answer_id, field_id, option_id; position | Einzel-/Mehrfachauswahl mit FKs auf zulässige Optionen. |
| `permission_patterns` | question_revision_id, position; pattern | Bekannte geordnete Permission-Muster. |
| `question_intent_links` | question_revision_id, intent_id; purpose | Direct-Intent-Erstellung und Klärungszuordnung ohne Objektkopie. |
| `archive_cursors` | session_binding_id; native_revision; final_scan_complete; captured_at | Fortschritt der zentralen Archivaufnahme. |
| `archive_files` | revision_id, position; file_object_id; original_uri; name; mime; capture_state | Dateibeobachtung/-aufnahme einer Nachricht. |
| `file_objects` | id; sha256; byte_length; upload_state; deleted_at | Inhaltsidentität und Lebenszyklus originaler Datei-/Bildbytes. |
| `file_chunks` | file_object_id, offset; bytes | Einzige Bytehaltung, auch bei einer Datei aus nur einem Chunk. |

### G. Releases

| Tabelle | Schlüssel / wesentliche Attribute | Zuständigkeit |
| --- | --- | --- |
| `release_definitions` | id; project_id; script_git_oid; manifest_git_oid; contract_version | Unveränderliche ausführbare Release-Definition, nicht der heutige Checkout. |
| `release_fields` | id; definition_id; key; label; kind; required; typisierte Default-Spalten | Fachlich definierte Formularattribute. |
| `release_field_choices` | id; field_id; position; value | Zulässige Auswahlwerte einer konkreten Definition. |
| `releases` | id; definition_id; checkout_version_id; registration_id; state; cancel_requested; started_at; checkout_commit; checkout_dirty | Ein Release-Vorgang mit strukturierter Kündigungs-/Lease-Semantik. |
| `release_field_values` | release_id, field_id; passende skalare Wert-/Optionsspalten | Definierte Eingaben; kein frei beschreibbarer Key-Value-Speicher. |
| `release_log_entries` | release_id, sequence; occurred_at; text | Paginierbares append-only Log statt wachsendem Volltext im Listendatensatz. |

### H. Historie und Wiederholungsquittungen

| Tabelle | Schlüssel / wesentliche Attribute | Zuständigkeit |
| --- | --- | --- |
| `domain_events` | sequence; kind; occurred_at; device_id; request_id; bekannte Kontext-FKs | Kleiner Ereignisumschlag, keine vollständigen Fachobjektkopien. |
| `event_sequence` | singleton_id; last_committed_sequence | Transaktionale Commit-Reihenfolge. |
| `intent_changes` | event_sequence; intent_id; version_id; from_state; to_state | Historischer Intent-Übergang. |
| `command_changes` | event_sequence; command_id; from_state; to_state; result_id | Historischer Ausführungsübergang. |
| `session_changes` | event_sequence; session_id; from_state; to_state; control_request_id | Historischer Session-/Handoff-Übergang. |
| `release_changes` | event_sequence; release_id; from_state; to_state | Historischer Release-Übergang. |
| `control_changes` | event_sequence; control_request_id; from_state; to_state; proof_id | Historischer Steuerungs-/Nachweisübergang. |
| `mutation_requests` | id; owner_key; operation; fingerprint; state; response_contract_version; completed_at | Idempotenz und Rechtegeltungsbereich, keine serialisierte Antwort. |
| `request_project_results` | request_id, position; project_version_id; event_sequence; status_code | Historisches Projektergebnis einer bekannten Mutation. |
| `request_intent_results` | request_id, position; intent_change_sequence; status_code | Exakter früherer Intent-Inhalt und Status über Version/Übergang. |
| `request_command_results` | request_id, position; command_change_sequence; result_id; status_code | Command-/Ergebnisquittung. |
| `request_question_results` | request_id, position; question_revision_id; answer_id; state_at_reply; status_code | Historische Frage-/Antwortquittung. |
| `request_configuration_results` | request_id, position; configuration_id; bekannte Access-/MCP-/Skill-Versions-FKs; status_code | Geschlossene Konfigurationsantwortvarianten mit XOR-CHECKs. |
| `request_control_results` | request_id, position; control_change_sequence; bekannte Compaction-/Reset-/Purge-FKs; status_code | Geschlossene Steuerungsantwortvarianten. |
| `request_release_results` | request_id, position; release_change_sequence; status_code | Historischer Release-Status ohne Zugriff auf den heutigen Stand. |

### I. Dienste, Synchronisierung und Leases

| Tabelle | Schlüssel / wesentliche Attribute | Zuständigkeit |
| --- | --- | --- |
| `notifications` | id; event_sequence; deduplication_key; authored_title; kind | Zustellungsanlass; authored_title nur eigenständiger Meldungstext, kein separat gepflegter Ticket-Titel. |
| `notification_reads` | owner_key, notification_id; read_at | Besitzergebundene Lesebestätigung. |
| `notification_endpoints` | id; device_id; kind; destination; credential_reference_id; disabled_at | Expliziter Webhook-/Push-Endpunkt. |
| `notification_deliveries` | endpoint_id, notification_id; state; attempts; next_attempt_at; delivered_at | Gemeinsamer Zustellungs-/Retry-Vorgang, kein zweiter Vollnachrichtenspeicher. |
| `edit_leases` | intent_id; owner_device_id; lease_token; expires_at | Explizite temporäre Bearbeitungssperre. |
| `operation_leases` | id; kind; project_id; runner_id; command_id; release_id; owner_registration_id; token; expires_at | Bekannte Restart-/Publication-/Release-Leases; typisierte Ziel-FKs und Varianten-CHECKs. |
| `project_sync_state` | project_id; head_oid; revision; bootstrap_at | Aktueller fachlicher Synchronisationsstand. |
| `project_sync_sources` | project_id, checkout_id; observed_oid; replaced_oid | Beobachteter Quellstand je konkretem Checkout statt generischem Quellschlüssel. |
| `project_sync_conflicts` | project_id, position; commit_oid | Konkrete offene Konfliktstände. |
| `project_sync_runner_state` | project_id, runner_id; blocked_reason; repair_request_id | Runner-spezifischer fachlicher Reparaturzustand. |
| `schema_migrations` | version; applied_at | Technischer Schemafortschritt, kein Fachobjekt. |

### J. Nur instanzlokale Runtime, nicht dauerhaftes Fachmodell

| Tabelle | Schlüssel / wesentliche Attribute | Zuständigkeit |
| --- | --- | --- |
| `runner_presence` | registration_id; heartbeat_at; automatic_contact_at; can_agent; can_checkpoint; can_local_mcp; can_remote_mcp; local_source; server_runner | Ein aktueller Runtime-Zustand mit konkreten typisierten Fähigkeitsflags, kein JSON-Array oder generischer Capability-Payload. |
| `checkout_presence` | checkout_id; registration_id; observed_oid; seen_at | Verfügbarkeit eines konkreten Checkouts, kein zweiter dauerhafter Sync-Stand. |

Die beiden Runtime-Tabellen ersetzen vorhandene instanzlokale Zustände. Sie sind
kein vorgeschlagener Performance-Read-Store. Abgeleitete Zähler werden nicht
zusätzlich persistiert. Aktuelle Registrierungs-/Boot-Identität bleibt in
`runner_registrations`.

## Runner: eigener Bedarf statt Factory-Spiegelung

Der maßgebliche Runner-Katalog steht in [runner.md](runner.md): **40 lokale
Basis-Tabellen**, jede mit konkretem Ausführungs-/Recovery-/Zustellbedarf.
Die verworfene 63-Tabellen-Liste wurde entfernt. Es gibt keine zusätzlichen
43 portablen Factory-Tabellen und keine vollständige Konfigurationsspiegelung.
Der Runner bekommt die effektiven Eingaben des einzelnen Commands.

## Zählung und Aussagegrenze

Der Factory-Basisentwurf umfasst **148** benannte Tabellen, davon zwei nur
instanzlokale Runtime-Tabellen. Der Runner-Basisentwurf umfasst **40**.
Die Zählung ergibt sich aus den eindeutigen Zeilen ihrer Katalogsektionen,
nicht aus einer vorab festgelegten Wunschzahl.

Zusätzliche tatsächlich benötigte Tool-/Native-Vertragsvarianten und bisher
nicht feldweise abgebildete Event-/Antwortvarianten können Tabellen oder Spalten
ergänzen. Insbesondere ersetzt „unterstützter Adapter“ keinen Verlustfreiheits-
nachweis für bestehende Nachrichten. **Die Tabellenzahl ist daher kein
freigegebener endgültiger Migrationsumfang.**
