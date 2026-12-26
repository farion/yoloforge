CREATE INDEX tickets_project ON tickets(project_id);
CREATE UNIQUE INDEX projects_ticket_key ON projects(key) WHERE key<>'';
CREATE UNIQUE INDEX tickets_human_key ON tickets(key) WHERE key<>'';
CREATE INDEX stream_tickets_by_stream ON stream_tickets(stream_id);
CREATE INDEX runner_commands ON commands(runner_id,state);
CREATE UNIQUE INDEX one_active_command_per_stream ON commands(stream_id) WHERE state IN ('pending','accepted');
CREATE INDEX commands_stream_order ON commands(stream_id,rowid DESC);
CREATE INDEX commands_metadata_agents ON commands(stream_id,rowid DESC) WHERE kind='run_agent';
CREATE INDEX commands_typed_agent_queue ON commands(runner_id,state,created_ms,id) WHERE kind='run_agent';
CREATE INDEX commands_typed_stream ON commands(stream_id,created_ms DESC,id DESC);
CREATE INDEX commands_typed_intent_key ON commands(intent_key,id) WHERE intent_key IS NOT NULL;
CREATE INDEX commands_stream_id_page ON commands(stream_id,id DESC);
CREATE INDEX command_agents_root ON command_agents(continuation_root,command_id);
CREATE INDEX command_agents_review ON command_agents(review_of,review_source,command_id);
CREATE INDEX command_attachments_blob ON command_attachments(blob_digest);
CREATE INDEX command_attachments_encoded ON command_attachments(encoded_sha256,command_id);
CREATE INDEX command_results_published ON command_results(command_id) WHERE kind='agent' AND publication_confirmed;
CREATE INDEX tickets_list_drafts ON tickets(project_id,created_ms DESC,id DESC) WHERE draft;
CREATE INDEX tickets_project_id_page ON tickets(project_id,id DESC);
CREATE INDEX streams_project_id_page ON streams(project_id,id DESC);
CREATE INDEX projects_active_id_page ON projects(id DESC) WHERE NOT deleted;
CREATE INDEX questions_command_id_page ON questions(command_id,id DESC);
CREATE INDEX questions_list_state ON questions(state,rowid DESC);
CREATE INDEX questions_command_state ON questions(command_id,state,rowid DESC);
CREATE INDEX runner_active_name ON runner_identities(lower(name)) WHERE NOT removed;
CREATE INDEX devices_active_runner ON devices(runner_id) WHERE revoked=0 AND runner_id IS NOT NULL;
CREATE INDEX knowledge_project ON knowledge(project_id,retired,priority);
CREATE INDEX controls_command ON controls(command_id) WHERE command_id IS NOT NULL;
CREATE INDEX compaction_command ON compactions(command_id);
CREATE INDEX compaction_latest ON compactions(command_id,rowid DESC NULLS LAST,request_id DESC);
CREATE INDEX runtime_terminations_stream ON runtime_terminations(stream_id,state);
CREATE INDEX runtime_termination_runner_state ON runtime_terminations(runner_id,state,command_id);
CREATE INDEX archive_status_final_scan ON archive_status(command_id) WHERE final_scan_complete;
CREATE INDEX archive_command ON archive_messages(command_id,sequence);
CREATE INDEX archive_message_version ON archive_messages(command_id,message_id,sequence);
CREATE INDEX archive_messages_child_sequence ON archive_messages(command_id,child_session_id,sequence) WHERE child_session_id IS NOT NULL;
CREATE UNIQUE INDEX archive_messages_child_identity ON archive_messages(command_id,child_session_id,message_id) WHERE child_session_id IS NOT NULL;
CREATE INDEX archive_messages_root_sequence ON archive_messages(command_id,sequence) WHERE child_session_id IS NULL;
CREATE INDEX directs_project ON directs(project_id);
CREATE UNIQUE INDEX direct_reference ON directs(reference) WHERE reference IS NOT NULL;
CREATE INDEX directs_project_archive_page ON directs(project_id,(state='archived'),created_ms DESC,id DESC) WHERE NOT release_agent;
CREATE INDEX direct_result_intents_direct ON direct_result_intents(direct_id);
CREATE INDEX direct_deferred_prompts_fifo ON session_prompt_queue(deferred_direct_id,sequence) WHERE deferred_direct_id IS NOT NULL;
CREATE INDEX session_prompt_queue_command ON session_prompt_queue(command_id,sequence);
CREATE UNIQUE INDEX validations_current_source ON validations(source_id) WHERE retired=0;
CREATE INDEX validations_ticket ON validations(ticket_id);
CREATE INDEX supervisor_pending ON supervisor_evaluations(project_id,resolved);
CREATE INDEX supervisor_target_order ON supervisor_evaluations(target_command_id,rowid DESC);
CREATE INDEX supervisor_policies_due ON supervisor_policies(next_ms,project_id) WHERE enabled AND remaining_evaluations>0;
CREATE INDEX draft_resets_runner ON draft_resets(runner_id,completed);
CREATE UNIQUE INDEX project_release_lock ON project_releases(project_id) WHERE active=1;
CREATE INDEX project_release_history ON project_releases(project_id);
CREATE INDEX project_integrations_memory ON project_integrations(project_id,sequence)
    WHERE status='integrated' AND command_id IS NOT NULL AND base_oid IS NOT NULL AND base_oid<>result_oid;
CREATE INDEX memory_project_observations ON memory_evaluations(knowledge_id) WHERE outcome='stored_project_observation';
CREATE INDEX project_merger_git_legacy_page ON project_merger_git_operations(project_id,sequence DESC) WHERE integration_step IS NULL;
CREATE INDEX merger_git_batches ON project_merger_git_operations(project_id,batch_sequence) WHERE batch_sequence IS NOT NULL;
CREATE INDEX project_merger_git_integration_preview ON project_merger_git_operations(project_id,integration_sequence,sequence DESC)
    WHERE integration_step IS NULL;
CREATE INDEX statistics_sources_source ON statistics_sources(source);
CREATE INDEX scheduler_runs_stream_current ON scheduler_runs(stream_id) INCLUDE(agent_id,prepare_id);
CREATE INDEX events_question_push ON events(kind,sequence);
CREATE INDEX events_aggregate_kind_order ON events(aggregate_id,kind,sequence) INCLUDE(created_unix_ms);
CREATE INDEX events_kind_activity ON events(kind,aggregate_id,created_unix_ms);
CREATE INDEX events_failed_command_activity ON events(aggregate_id,created_unix_ms) WHERE kind='command.updated' AND entity_state='failed';
CREATE INDEX events_accepted_command_activity ON events(aggregate_id) WHERE entity_state='accepted';
CREATE INDEX events_release_failure_list ON events(sequence DESC,project_id) WHERE kind='release.finished' AND entity_state='failed';
CREATE INDEX events_supervisor_target ON events(source_command_id,sequence DESC) WHERE kind='supervisor.evaluation' AND source_command_id IS NOT NULL;
CREATE INDEX events_token_assignments ON events(kind,aggregate_id) INCLUDE(command_id,previous_command_id,previous_root_id)
    WHERE kind IN ('ticket.updated','task.routing_run','task.title_run','intent.draft_reset_requested',
        'task.retried','task.session_recovered','task.merger_recovered','task.workspace_requeued',
        'intent.action','implementation.restart','discussion.restart','discussion.implement');
CREATE INDEX events_purge_history ON events(aggregate_id,ticket_id,project_id,entity_key,command_id)
    WHERE ticket_id IS NOT NULL AND project_id IS NOT NULL;
CREATE INDEX events_aggregate_sequence ON events(aggregate_id,sequence DESC);
CREATE INDEX events_ticket_command_sequence ON events(command_id,sequence DESC) WHERE ticket_id=aggregate_id;
CREATE INDEX events_ticket_session_sequence ON events(requested_session_id,sequence DESC) WHERE ticket_id=aggregate_id;
ALTER TABLE events SET(autovacuum_vacuum_scale_factor=0.02,autovacuum_vacuum_insert_scale_factor=0.02,autovacuum_analyze_scale_factor=0.02);
CREATE VIEW archived_intents AS
SELECT t.id,t.project_id,t.revision,
    (t.execution_command IS NOT NULL OR t.requested_session IS NOT NULL
     OR EXISTS(SELECT 1 FROM stream_tickets link WHERE link.ticket_id=t.id)) AS has_context
FROM tickets t WHERE NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
    AND t.status IN ('cancelled','done','accepted','discussion_closed');
