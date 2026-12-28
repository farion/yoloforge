CREATE FUNCTION factory_guard_event_sources() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.action IS DISTINCT FROM NEW.action THEN
        IF EXISTS(SELECT 1 FROM history_stream_control WHERE event_sequence=OLD.sequence AND action_event_source UNION ALL SELECT 1 FROM history_intent_action_evidence WHERE event_sequence=OLD.sequence AND action_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical action is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.agent_phase IS DISTINCT FROM NEW.agent_phase THEN
        IF EXISTS(SELECT 1 FROM history_runner_command WHERE event_sequence=OLD.sequence AND agent_progress_phase_event_source UNION ALL SELECT 1 FROM history_manual_prompt_receipt WHERE event_sequence=OLD.sequence AND agent_progress_phase_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical agent_phase is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.agent_role IS DISTINCT FROM NEW.agent_role THEN
        IF EXISTS(SELECT 1 FROM history_runner_command WHERE event_sequence=OLD.sequence AND agent_spec_role_event_source UNION ALL SELECT 1 FROM history_manual_prompt_receipt WHERE event_sequence=OLD.sequence AND agent_spec_role_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical agent_role is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.bool_flag IS DISTINCT FROM NEW.bool_flag THEN
        IF EXISTS(SELECT 1 FROM history_ticket WHERE event_sequence=OLD.sequence AND draft_event_source UNION ALL SELECT 1 FROM history_supervisor_evaluation WHERE event_sequence=OLD.sequence AND resolved_event_source UNION ALL SELECT 1 FROM history_task_retry_evidence WHERE event_sequence=OLD.sequence AND fresh_session_event_source UNION ALL SELECT 1 FROM history_publication_retry_evidence WHERE event_sequence=OLD.sequence AND merger_event_source UNION ALL SELECT 1 FROM history_scheduler_blocked_evidence WHERE event_sequence=OLD.sequence AND missing_model_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical bool_flag is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.boot_id IS DISTINCT FROM NEW.boot_id THEN
        IF EXISTS(SELECT 1 FROM history_native_runner_boot WHERE event_sequence=OLD.sequence AND boot_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical boot_id is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.boot_machine IS DISTINCT FROM NEW.boot_machine THEN
        IF EXISTS(SELECT 1 FROM history_native_runner_boot WHERE event_sequence=OLD.sequence AND machine_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical boot_machine is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.command_id IS DISTINCT FROM NEW.command_id THEN
        IF EXISTS(SELECT 1 FROM history_ticket WHERE event_sequence=OLD.sequence AND execution_command_event_source UNION ALL SELECT 1 FROM history_runner_command WHERE event_sequence=OLD.sequence AND id_event_source UNION ALL SELECT 1 FROM history_question WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_stream_control WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_queued_prompt_receipt WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_steer_session_prompt WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_runtime_termination WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_compaction WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_draft_reset WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_runtime_binding WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_supervisor_evaluation WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_checkpoint_spec WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_reconcile_publication WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_intent_problem WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_memory_evaluation WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_question_orchestrator_evaluation WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_publication_approval_evidence WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_intent_action_evidence WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_validation_evidence WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_publication_retry_evidence WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_routing_decision_evidence WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_routing_run_evidence WHERE event_sequence=OLD.sequence AND command_id_event_source UNION ALL SELECT 1 FROM history_interrupt_session WHERE event_sequence=OLD.sequence AND command_id_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical command_id is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.command_kind IS DISTINCT FROM NEW.command_kind THEN
        IF EXISTS(SELECT 1 FROM history_runner_command WHERE event_sequence=OLD.sequence AND kind_event_source UNION ALL SELECT 1 FROM history_manual_prompt_receipt WHERE event_sequence=OLD.sequence AND kind_event_source UNION ALL SELECT 1 FROM history_review_job WHERE event_sequence=OLD.sequence AND kind_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical command_kind is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.entity_key IS DISTINCT FROM NEW.entity_key THEN
        IF EXISTS(SELECT 1 FROM history_project WHERE event_sequence=OLD.sequence AND key_event_source UNION ALL SELECT 1 FROM history_ticket WHERE event_sequence=OLD.sequence AND key_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical entity_key is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.entity_state IS DISTINCT FROM NEW.entity_state THEN
        IF EXISTS(SELECT 1 FROM history_ticket WHERE event_sequence=OLD.sequence AND status_event_source UNION ALL SELECT 1 FROM history_runner_command WHERE event_sequence=OLD.sequence AND state_event_source UNION ALL SELECT 1 FROM history_workstream WHERE event_sequence=OLD.sequence AND status_event_source UNION ALL SELECT 1 FROM history_question WHERE event_sequence=OLD.sequence AND state_event_source UNION ALL SELECT 1 FROM history_stream_control WHERE event_sequence=OLD.sequence AND state_event_source UNION ALL SELECT 1 FROM history_runtime_termination WHERE event_sequence=OLD.sequence AND state_event_source UNION ALL SELECT 1 FROM history_direct WHERE event_sequence=OLD.sequence AND state_event_source UNION ALL SELECT 1 FROM history_compaction WHERE event_sequence=OLD.sequence AND state_event_source UNION ALL SELECT 1 FROM history_release WHERE event_sequence=OLD.sequence AND status_event_source UNION ALL SELECT 1 FROM history_manual_prompt_receipt WHERE event_sequence=OLD.sequence AND state_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical entity_state is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.mcp_blocker_id IS DISTINCT FROM NEW.mcp_blocker_id THEN
        IF EXISTS(SELECT 1 FROM history_intent_problem WHERE event_sequence=OLD.sequence AND mcp_id_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical mcp_blocker_id is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.mcp_blocker_optional IS DISTINCT FROM NEW.mcp_blocker_optional THEN
        IF EXISTS(SELECT 1 FROM history_intent_problem WHERE event_sequence=OLD.sequence AND mcp_optional_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical mcp_blocker_optional is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.outcome IS DISTINCT FROM NEW.outcome THEN
        IF EXISTS(SELECT 1 FROM history_supervisor_evaluation WHERE event_sequence=OLD.sequence AND outcome_event_source UNION ALL SELECT 1 FROM history_memory_evaluation WHERE event_sequence=OLD.sequence AND outcome_event_source UNION ALL SELECT 1 FROM history_question_orchestrator_evaluation WHERE event_sequence=OLD.sequence AND outcome_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical outcome is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.previous_command_id IS DISTINCT FROM NEW.previous_command_id THEN
        IF EXISTS(SELECT 1 FROM history_task_retry_evidence WHERE event_sequence=OLD.sequence AND previous_command_event_source UNION ALL SELECT 1 FROM history_workspace_requeue_evidence WHERE event_sequence=OLD.sequence AND previous_command_event_source UNION ALL SELECT 1 FROM history_legacy_workspace_continuation WHERE event_sequence=OLD.sequence AND previous_command_event_source UNION ALL SELECT 1 FROM history_intent_action_evidence WHERE event_sequence=OLD.sequence AND previous_command_event_source UNION ALL SELECT 1 FROM history_publication_retry_evidence WHERE event_sequence=OLD.sequence AND previous_command_event_source UNION ALL SELECT 1 FROM history_merger_recovery_evidence WHERE event_sequence=OLD.sequence AND previous_command_event_source UNION ALL SELECT 1 FROM history_folder_retry_evidence WHERE event_sequence=OLD.sequence AND previous_command_event_source UNION ALL SELECT 1 FROM history_discussion_evidence WHERE event_sequence=OLD.sequence AND previous_command_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical previous_command_id is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.previous_root_id IS DISTINCT FROM NEW.previous_root_id THEN
        IF EXISTS(SELECT 1 FROM history_discussion_evidence WHERE event_sequence=OLD.sequence AND previous_root_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical previous_root_id is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.project_id IS DISTINCT FROM NEW.project_id THEN
        IF EXISTS(SELECT 1 FROM history_ticket WHERE event_sequence=OLD.sequence AND project_id_event_source UNION ALL SELECT 1 FROM history_workstream WHERE event_sequence=OLD.sequence AND project_id_event_source UNION ALL SELECT 1 FROM history_direct WHERE event_sequence=OLD.sequence AND project_id_event_source UNION ALL SELECT 1 FROM history_release WHERE event_sequence=OLD.sequence AND project_event_source UNION ALL SELECT 1 FROM history_scheduler_policy WHERE event_sequence=OLD.sequence AND project_id_event_source UNION ALL SELECT 1 FROM history_token_budget WHERE event_sequence=OLD.sequence AND project_id_event_source UNION ALL SELECT 1 FROM history_supervisor_policy WHERE event_sequence=OLD.sequence AND project_id_event_source UNION ALL SELECT 1 FROM history_knowledge_note WHERE event_sequence=OLD.sequence AND project_id_event_source UNION ALL SELECT 1 FROM history_supervisor_evaluation WHERE event_sequence=OLD.sequence AND project_id_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical project_id is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.reason IS DISTINCT FROM NEW.reason THEN
        IF EXISTS(SELECT 1 FROM history_ticket WHERE event_sequence=OLD.sequence AND routing_note_event_source UNION ALL SELECT 1 FROM history_runner_command WHERE event_sequence=OLD.sequence AND result_git_summary_event_source UNION ALL SELECT 1 FROM history_runner_command WHERE event_sequence=OLD.sequence AND result_workspace_error_event_source UNION ALL SELECT 1 FROM history_runtime_termination WHERE event_sequence=OLD.sequence AND reason_event_source UNION ALL SELECT 1 FROM history_runtime_termination WHERE event_sequence=OLD.sequence AND result_git_summary_event_source UNION ALL SELECT 1 FROM history_runtime_termination WHERE event_sequence=OLD.sequence AND result_workspace_error_event_source UNION ALL SELECT 1 FROM history_compaction WHERE event_sequence=OLD.sequence AND reason_event_source UNION ALL SELECT 1 FROM history_session_closure WHERE event_sequence=OLD.sequence AND reason_event_source UNION ALL SELECT 1 FROM history_manual_prompt_receipt WHERE event_sequence=OLD.sequence AND result_git_summary_event_source UNION ALL SELECT 1 FROM history_manual_prompt_receipt WHERE event_sequence=OLD.sequence AND result_workspace_error_event_source UNION ALL SELECT 1 FROM history_intent_problem WHERE event_sequence=OLD.sequence AND reason_event_source UNION ALL SELECT 1 FROM history_workspace_requeue_evidence WHERE event_sequence=OLD.sequence AND reason_event_source UNION ALL SELECT 1 FROM history_purge_blocked_evidence WHERE event_sequence=OLD.sequence AND blocker_event_source UNION ALL SELECT 1 FROM history_scheduler_blocked_evidence WHERE event_sequence=OLD.sequence AND reason_event_source UNION ALL SELECT 1 FROM history_task_reallocated_evidence WHERE event_sequence=OLD.sequence AND reason_event_source UNION ALL SELECT 1 FROM history_chat_admin_grant_event WHERE event_sequence=OLD.sequence AND reason_event_source UNION ALL SELECT 1 FROM history_chat_admin_mutation_event WHERE event_sequence=OLD.sequence AND reason_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical reason is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.requested_session_id IS DISTINCT FROM NEW.requested_session_id THEN
        IF EXISTS(SELECT 1 FROM history_ticket WHERE event_sequence=OLD.sequence AND requested_session_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical requested_session_id is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.retry_of_command_id IS DISTINCT FROM NEW.retry_of_command_id THEN
        IF EXISTS(SELECT 1 FROM history_publication_approval_evidence WHERE event_sequence=OLD.sequence AND retry_of_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical retry_of_command_id is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.reviewer_id IS DISTINCT FROM NEW.reviewer_id THEN
        IF EXISTS(SELECT 1 FROM history_legacy_validation_approval WHERE event_sequence=OLD.sequence AND reviewer_id_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical reviewer_id is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.runner_id IS DISTINCT FROM NEW.runner_id THEN
        IF EXISTS(SELECT 1 FROM history_runner_command WHERE event_sequence=OLD.sequence AND runner_id_event_source UNION ALL SELECT 1 FROM history_workstream WHERE event_sequence=OLD.sequence AND runner_id_event_source UNION ALL SELECT 1 FROM history_runtime_termination WHERE event_sequence=OLD.sequence AND runner_id_event_source UNION ALL SELECT 1 FROM history_manual_prompt_receipt WHERE event_sequence=OLD.sequence AND runner_id_event_source UNION ALL SELECT 1 FROM history_device WHERE event_sequence=OLD.sequence AND runner_id_event_source UNION ALL SELECT 1 FROM history_runtime_binding WHERE event_sequence=OLD.sequence AND runner_id_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical runner_id is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.solution IS DISTINCT FROM NEW.solution THEN
        IF EXISTS(SELECT 1 FROM history_intent_problem WHERE event_sequence=OLD.sequence AND solution_event_source UNION ALL SELECT 1 FROM history_purge_blocked_evidence WHERE event_sequence=OLD.sequence AND solution_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical solution is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.source_command_id IS DISTINCT FROM NEW.source_command_id THEN
        IF EXISTS(SELECT 1 FROM history_supervisor_evaluation WHERE event_sequence=OLD.sequence AND target_command_id_event_source UNION ALL SELECT 1 FROM history_memory_evaluation WHERE event_sequence=OLD.sequence AND source_command_id_event_source UNION ALL SELECT 1 FROM history_publication_approval_evidence WHERE event_sequence=OLD.sequence AND source_command_id_event_source UNION ALL SELECT 1 FROM history_validation_evidence WHERE event_sequence=OLD.sequence AND source_command_id_event_source UNION ALL SELECT 1 FROM history_legacy_validation_approval WHERE event_sequence=OLD.sequence AND source_command_id_event_source UNION ALL SELECT 1 FROM history_publication_retry_evidence WHERE event_sequence=OLD.sequence AND source_command_id_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical source_command_id is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    IF OLD.ticket_id IS DISTINCT FROM NEW.ticket_id THEN
        IF EXISTS(SELECT 1 FROM history_ticket WHERE event_sequence=OLD.sequence AND id_event_source UNION ALL SELECT 1 FROM history_workstream WHERE event_sequence=OLD.sequence AND id_event_source UNION ALL SELECT 1 FROM history_direct WHERE event_sequence=OLD.sequence AND id_event_source UNION ALL SELECT 1 FROM history_draft_reset WHERE event_sequence=OLD.sequence AND ticket_id_event_source UNION ALL SELECT 1 FROM history_knowledge_note WHERE event_sequence=OLD.sequence AND id_event_source UNION ALL SELECT 1 FROM history_knowledge_note WHERE event_sequence=OLD.sequence AND ticket_id_event_source UNION ALL SELECT 1 FROM history_intent_problem WHERE event_sequence=OLD.sequence AND ticket_id_event_source UNION ALL SELECT 1 FROM history_purge_blocked_evidence WHERE event_sequence=OLD.sequence AND ticket_id_event_source UNION ALL SELECT 1 FROM history_purge_evidence WHERE event_sequence=OLD.sequence AND ticket_id_event_source UNION ALL SELECT 1 FROM history_session_reopened_evidence WHERE event_sequence=OLD.sequence AND ticket_id_event_source) THEN
            RAISE EXCEPTION 'event/%: referenced historical ticket_id is immutable', OLD.sequence USING ERRCODE='23514';
        END IF;
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER events_historical_sources_immutable BEFORE UPDATE ON events
FOR EACH ROW EXECUTE FUNCTION factory_guard_event_sources();
