-- Typed failure categories are distinct from automatic recovery operations.
ALTER TABLE command_recovery_actions DROP CONSTRAINT IF EXISTS command_recovery_actions_action_check;
ALTER TABLE command_recovery_actions ADD CONSTRAINT command_recovery_actions_action_check CHECK(action IN (
    'reconnect_open_code','restore_session','deliver_prompt','deliver_followup',
    'model_missing','model_mismatch','wait_for_session','wait_for_prompt_receipt','wait_for_runtime',
    'storage_full','permission_denied','internal_error','mcp_problem','git_failure',
    'external_file_missing','model_unavailable','service_unavailable'));

-- Keep the concrete processing error with its integration, never a second
-- independently editable copy on the originating intent.
ALTER TABLE project_integrations ADD COLUMN processing_error TEXT;

-- Retire migration-only user tasks without replaying native execution.
UPDATE tickets t SET status=CASE
    WHEN EXISTS(SELECT 1 FROM project_integrations i
        JOIN commands c ON c.id=t.execution_command
        LEFT JOIN command_agents a ON a.command_id=c.id
        WHERE i.command_id=COALESCE(a.merge_source,a.approved_publication_source,c.id)
            AND i.status='integrated' AND i.result_oid IS NOT NULL)
        THEN 'target_main_confirmed'
    ELSE 'recovery_queued' END,
    routing_note=CASE WHEN EXISTS(SELECT 1 FROM project_integrations i
        WHERE i.command_id=t.execution_command AND i.status='integrated' AND i.result_oid IS NOT NULL)
        THEN 'Die technische Verarbeitung ist abgeschlossen; der Intent wartet auf Abnahme.'
        ELSE 'Die Factory ordnet den gespeicherten Arbeitsstand automatisch dem bestehenden Intent zu.' END,
    revision=revision+1
WHERE t.status IN ('legacy_factory_confirmed','state_unresolved');
