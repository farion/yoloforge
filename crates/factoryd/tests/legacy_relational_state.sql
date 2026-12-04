-- Test fixture only: restore the pre-71 shape before exercising old upgrades.
ALTER TABLE supervisor_policies ADD COLUMN data text;
UPDATE supervisor_policies SET data=jsonb_build_object(
    'project_id',project_id,'stream_id',stream_id,'revision',revision,'enabled',enabled,
    'remaining_evaluations',remaining_evaluations,'interval_seconds',interval_seconds,'next_unix_ms',next_ms)::text;
ALTER TABLE supervisor_policies ALTER COLUMN data SET NOT NULL,
    ADD CONSTRAINT supervisor_policies_data_check CHECK(data IS JSON),
    DROP COLUMN revision,DROP COLUMN enabled,DROP COLUMN remaining_evaluations,DROP COLUMN interval_seconds,DROP COLUMN next_ms;

ALTER TABLE reviews ADD COLUMN data text;
UPDATE reviews SET data=CASE kind WHEN 'review' THEN jsonb_build_object(
    'kind',kind,'checkpoint',jsonb_build_object('command_id',checkpoint_command,'commit',checkpoint_commit,
        'bundle_sha256',checkpoint_sha256,'bundle_bytes',checkpoint_bytes),
    'target_branch',target_branch,'target_commit',target_commit,'test_command',test_command)
    ELSE jsonb_build_object('kind',kind,'review_command',review_command,'target_branch',target_branch,
        'target_commit',target_commit,'candidate_commit',candidate_commit) END::text;
ALTER TABLE reviews ALTER COLUMN data SET NOT NULL,
    ADD CONSTRAINT reviews_data_check CHECK(data IS JSON),DROP CONSTRAINT reviews_variant,
    DROP COLUMN kind,DROP COLUMN target_branch,DROP COLUMN target_commit,DROP COLUMN checkpoint_command,
    DROP COLUMN checkpoint_commit,DROP COLUMN checkpoint_sha256,DROP COLUMN checkpoint_bytes,
    DROP COLUMN test_command,DROP COLUMN review_command,DROP COLUMN candidate_commit;
ALTER TABLE hosted_reviews ADD COLUMN data text;
UPDATE hosted_reviews SET data=jsonb_build_object('review_command',command_id,'candidate_commit',candidate_commit,
    'target_branch',target_branch,'publication_branch',publication_branch,'repository',repository,'url',url)::text;
ALTER TABLE hosted_reviews ALTER COLUMN data SET NOT NULL,
    ADD CONSTRAINT hosted_reviews_data_check CHECK(data IS JSON),DROP COLUMN candidate_commit,
    DROP COLUMN target_branch,DROP COLUMN publication_branch,DROP COLUMN repository,DROP COLUMN url;

ALTER TABLE project_sync ADD COLUMN data text;
UPDATE project_sync p SET data=jsonb_build_object(
    'head',p.head,'revision',p.revision,'bootstrap_ms',p.bootstrap_ms,
    'conflict',COALESCE((SELECT jsonb_agg(c.oid ORDER BY c.position)
        FROM project_sync_conflicts c WHERE c.project_id=p.project_id),'[]'::jsonb),
    'observed',COALESCE((SELECT jsonb_object_agg(s.source_key,s.observed_oid)
        FROM project_sync_sources s WHERE s.project_id=p.project_id AND s.observed_oid IS NOT NULL),'{}'::jsonb),
    'replace',COALESCE((SELECT jsonb_object_agg(s.source_key,s.replaced_oid)
        FROM project_sync_sources s WHERE s.project_id=p.project_id AND s.replaced_oid IS NOT NULL),'{}'::jsonb),
    'blocked',COALESCE((SELECT jsonb_object_agg(r.runner_key,r.blocked_reason)
        FROM project_sync_runner_state r WHERE r.project_id=p.project_id AND r.blocked_reason IS NOT NULL),'{}'::jsonb),
    'repairs',COALESCE((SELECT jsonb_object_agg(r.runner_key,r.repair_request)
        FROM project_sync_runner_state r WHERE r.project_id=p.project_id AND r.repair_request IS NOT NULL),'{}'::jsonb))::text;
DROP TABLE project_sync_sources;
DROP TABLE project_sync_conflicts;
DROP TABLE project_sync_runner_state;
ALTER TABLE project_sync ALTER COLUMN data SET NOT NULL,
    DROP CONSTRAINT project_sync_project,DROP COLUMN head,DROP COLUMN revision,DROP COLUMN bootstrap_ms;

ALTER TABLE compactions ADD COLUMN data text;
UPDATE compactions SET data=jsonb_build_object(
    'request_id',request_id,'command_id',command_id,'session_id',session_id,'message_id',message_id,
    'reason',reason,'revision',revision,'state',state,'summary',summary)::text;
DROP INDEX compaction_latest;
ALTER TABLE compactions ALTER COLUMN data SET NOT NULL,
    ADD CONSTRAINT compactions_data_check CHECK(data IS JSON),
    DROP COLUMN session_id,DROP COLUMN message_id,DROP COLUMN reason,DROP COLUMN revision,
    DROP COLUMN state,DROP COLUMN summary;

ALTER TABLE controls ADD COLUMN data text;
UPDATE controls SET data=jsonb_strip_nulls(jsonb_build_object(
    'stream_id',stream_id,'request_id',request_id,'command_id',command_id,
    'action',action,'state',state,'summary',summary,'previous_status',previous_status,
    'proof',CASE WHEN proof_container_id IS NULL THEN NULL ELSE jsonb_build_object(
        'container_id',proof_container_id,'started_at',proof_started_at,'frozen',proof_frozen,
        'observed_unix_ms',proof_observed_ms) END,
    'retry',CASE WHEN retry_previous_request IS NULL THEN NULL ELSE jsonb_build_object(
        'previous_request',retry_previous_request,'reason',retry_reason) END))::text;
ALTER TABLE controls ALTER COLUMN data SET NOT NULL,
    ADD CONSTRAINT controls_data_check CHECK(data IS JSON),
    DROP CONSTRAINT controls_proof_group,DROP CONSTRAINT controls_retry_group,
    DROP COLUMN request_id,DROP COLUMN command_id,DROP COLUMN action,DROP COLUMN state,
    DROP COLUMN summary,DROP COLUMN previous_status,DROP COLUMN proof_container_id,
    DROP COLUMN proof_started_at,DROP COLUMN proof_frozen,DROP COLUMN proof_observed_ms,
    DROP COLUMN retry_previous_request,DROP COLUMN retry_reason;

ALTER TABLE token_budgets ADD COLUMN data text;
UPDATE token_budgets SET data=jsonb_build_object(
    'project_id',project_id,'revision',revision,'limits',jsonb_build_object(
        'work',work_limit,'orchestration',orchestration_limit,'memory',memory_limit))::text;
ALTER TABLE token_budgets ALTER COLUMN data SET NOT NULL,
    DROP COLUMN revision,DROP COLUMN work_limit,DROP COLUMN orchestration_limit,DROP COLUMN memory_limit;

ALTER TABLE scheduler_policies ADD COLUMN data text;
UPDATE scheduler_policies p SET data=jsonb_build_object(
    'project_id',p.project_id,'revision',p.revision,'enabled',p.enabled,'max_parallel',p.max_parallel,
    'runner_ids',COALESCE((SELECT jsonb_agg(r.runner_id ORDER BY r.position)
        FROM scheduler_policy_runners r WHERE r.project_id=p.project_id),'[]'::jsonb))::text;
DROP TABLE scheduler_policy_runners;
ALTER TABLE scheduler_policies ALTER COLUMN data SET NOT NULL,
    ADD CONSTRAINT scheduler_policies_data_check CHECK(data IS JSON),
    DROP COLUMN revision,DROP COLUMN enabled,DROP COLUMN max_parallel;

ALTER TABLE projects ADD COLUMN data text;
UPDATE projects p SET data=jsonb_build_object(
    'id',p.id,'revision',p.revision,'key',p.key,'name',p.name,
    'repository',p.repository,'base_branch',p.base_branch,'created_unix_ms',p.created_ms,
    'deleted',p.deleted,'paused',p.paused,'max_sessions',p.max_sessions,
    'runner_mapping',CASE p.mapping_kind WHEN 'automatic' THEN '"automatic"'::jsonb
        WHEN 'runner' THEN jsonb_build_object('runner',p.mapping_runner) ELSE NULL END,
    'logo',(SELECT jsonb_build_object('png_base64',replace(encode(b.content,'base64'),E'\n',''))
        FROM input_blobs b WHERE b.digest=p.logo_digest),
    'profile',jsonb_build_object('toolchain',p.profile_toolchain,'start_command',p.profile_start_command,
        'test_command',p.profile_test_command,'provider_id',p.profile_provider_id,'model_id',p.profile_model_id,
        'context_planning',CASE WHEN p.context_tokenizer IS NULL THEN NULL ELSE jsonb_build_object(
            'tokenizer',p.context_tokenizer,'knowledge_tokens',p.context_knowledge_tokens) END),
    'runner_bindings',COALESCE((SELECT jsonb_object_agg(r.runner_id,jsonb_build_object(
        'repository_path',r.repository_path,'service_registration',r.service_registration))
        FROM project_runner_bindings r WHERE r.project_id=p.id),'{}'::jsonb),
    'mirrors',COALESCE((SELECT jsonb_object_agg(m.runner_id,jsonb_build_object('path',m.path))
        FROM project_mirrors m WHERE m.project_id=p.id),'{}'::jsonb),
    'setup',(SELECT jsonb_build_object('runner_id',s.runner_id,'repository_source',s.repository_source,
        'repository_path',s.repository_path,'service_registration',s.service_registration,
        'harness',CASE WHEN s.harness_enabled THEN '{}'::jsonb ELSE NULL END)
        FROM project_setups s WHERE s.project_id=p.id))::text;
DROP TABLE project_setups;
DROP TABLE project_mirrors;
DROP TABLE project_runner_bindings;
DROP INDEX projects_selection;
ALTER TABLE projects ALTER COLUMN data SET NOT NULL,
    ADD CONSTRAINT projects_data_check CHECK(data IS JSON),
    DROP COLUMN revision,DROP COLUMN key,DROP COLUMN name,DROP COLUMN repository,
    DROP COLUMN base_branch,DROP COLUMN created_ms,DROP COLUMN deleted,DROP COLUMN paused,
    DROP COLUMN max_sessions,DROP COLUMN mapping_kind,DROP COLUMN mapping_runner,
    DROP COLUMN logo_digest,DROP COLUMN profile_toolchain,DROP COLUMN profile_start_command,
    DROP COLUMN profile_test_command,DROP COLUMN profile_provider_id,DROP COLUMN profile_model_id,
    DROP COLUMN context_tokenizer,DROP COLUMN context_knowledge_tokens;
DROP TABLE input_blobs;
CREATE UNIQUE INDEX projects_ticket_key ON projects(((data)::jsonb->>'key'))
    WHERE COALESCE(data::jsonb->>'key','')<>'';

ALTER TABLE session_closures ADD COLUMN data text;
UPDATE session_closures SET data=jsonb_build_object(
    'root_command_id',root_command_id,'request_id',request_id,
    'last_command_id',last_command_id,'session_id',session_id,
    'reason',reason,'closed_unix_ms',closed_unix_ms)::text;
ALTER TABLE session_closures ALTER COLUMN data SET NOT NULL,
    DROP COLUMN request_id, DROP COLUMN last_command_id, DROP COLUMN session_id,
    DROP COLUMN reason, DROP COLUMN closed_unix_ms;

ALTER TABLE input_purges ADD COLUMN cleanup_cursor text;
UPDATE input_purges SET cleanup_cursor=jsonb_build_object(
    'phase',cleanup_phase,'item',cleanup_item,'after',cleanup_after)::text;
ALTER TABLE input_purges DROP COLUMN cleanup_phase,
    DROP COLUMN cleanup_item, DROP COLUMN cleanup_after;

ALTER TABLE input_purge_jobs ADD COLUMN data text;
UPDATE input_purge_jobs j SET data=jsonb_build_object(
    'request_id',j.request_id,'ticket_id',j.ticket_id,'runner_id',j.runner_id,
    'commands',COALESCE((
        SELECT jsonb_agg(jsonb_build_object(
            'id',c.command_id,'root',c.root_command_id,
            'ownership_epoch',c.ownership_epoch,'may_have_session',c.may_have_session)
            ORDER BY c.position)
        FROM input_purge_job_commands c WHERE c.request_id=j.request_id
    ),'[]'::jsonb))::text;
ALTER TABLE input_purge_jobs ALTER COLUMN data SET NOT NULL;
DROP TABLE input_purge_job_commands;

ALTER TABLE runtime_bindings ADD COLUMN data text;
UPDATE runtime_bindings SET data=jsonb_build_object(
    'command_id',command_id,'stream_id',stream_id,'runner_id',runner_id,
    'ownership_epoch',ownership_epoch,'runtime',jsonb_build_object(
        'container_id',container_id,'started_at',started_at),
    'daemon_id',daemon_id,'endpoint',endpoint,'workspace',workspace)::text;
ALTER TABLE runtime_bindings ALTER COLUMN data SET NOT NULL,
    DROP COLUMN stream_id, DROP COLUMN runner_id, DROP COLUMN ownership_epoch,
    DROP COLUMN container_id, DROP COLUMN started_at,
    DROP COLUMN daemon_id, DROP COLUMN endpoint, DROP COLUMN workspace;

ALTER TABLE streams ADD COLUMN data text;
UPDATE streams s SET data=jsonb_build_object(
    'id',s.id,'project_id',s.project_id,'revision',s.revision,'goal',s.goal,
    'runner_id',s.runner_id,'ownership_epoch',s.ownership_epoch,'branch',s.branch,
    'status',s.status,'created_unix_ms',s.created_ms,
    'checkpoint',CASE WHEN s.checkpoint_command IS NULL THEN NULL ELSE jsonb_build_object(
        'command_id',s.checkpoint_command,'commit',s.checkpoint_commit,
        'bundle_sha256',s.checkpoint_sha256,'bundle_bytes',s.checkpoint_bytes) END,
    'ticket_ids',COALESCE((SELECT jsonb_agg(m.ticket_id ORDER BY m.position)
        FROM stream_memberships m WHERE m.stream_id=s.id),'[]'::jsonb))::text;

-- Restore exactly the legacy archive semantics before removing the new
-- membership relation. Migration tests then exercise the real old→new path.
CREATE OR REPLACE VIEW archived_intents AS
SELECT t.id, t.project_id, t.revision,
       (execution.id IS NOT NULL OR link.ticket_id IS NOT NULL
            OR t.archive_metadata->>'execution_command' IS NOT NULL
            OR t.archive_metadata->>'requested_session' IS NOT NULL) AS has_context
FROM tickets t
LEFT JOIN stream_tickets link ON link.ticket_id=t.id
LEFT JOIN commands execution ON execution.id=COALESCE(
    (SELECT id FROM commands WHERE id=t.archive_metadata->>'execution_command'),
    (SELECT c.id FROM streams s JOIN commands c ON c.stream_id=s.id
     WHERE (s.data::jsonb->'ticket_ids') ? t.id ORDER BY c.rowid DESC LIMIT 1))
CROSS JOIN LATERAL (SELECT execution.desktop_metadata AS doc OFFSET 0) run
CROSS JOIN LATERAL (SELECT COALESCE(run.doc#>>'{result,agent,summary}', '') AS summary OFFSET 0) result
WHERE NOT EXISTS (SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
AND CASE
    WHEN t.archive_metadata->>'status'='cancelled' THEN true
    WHEN COALESCE((t.archive_metadata->>'draft')::boolean,false) THEN false
    WHEN t.archive_metadata->>'status'='done' AND execution.state='failed'
         AND run.doc#>>'{agent_spec,role}'='merger' THEN true
    WHEN t.archive_metadata->>'status' IN ('blocked','validating','rework_queued') THEN false
    WHEN execution.id IS NULL THEN t.archive_metadata->>'status'='done'
    WHEN starts_with(result.summary,'[yoloforge:publication-conflict]')
      OR starts_with(result.summary,'[yoloforge:publication-blocked]')
      OR result.summary ~ '(?n)^Ergebnis im Arbeitsbereich erhalten; automatische Uebernahme in den Projektordner blockiert:' THEN false
    WHEN execution.state<>'succeeded' THEN false
    WHEN run.doc->>'kind'='target_git' THEN run.doc#>>'{result,git_succeeded}'='true'
         AND NOT EXISTS(SELECT 1 FROM questions q WHERE q.command_id=execution.id
                        AND q.data::jsonb->>'state'<>'answered')
    WHEN run.doc->>'kind'<>'run_agent' OR COALESCE((run.doc#>>'{agent_spec,read_only}')::boolean,false)
         OR COALESCE(run.doc#>>'{agent_progress,phase}',run.doc#>>'{result,agent,phase}') IS DISTINCT FROM 'succeeded' THEN false
    WHEN jsonb_typeof(run.doc#>'{workspace_spec,setup}')='object'
         AND run.doc#>>'{workspace_spec,target_git}' IS NULL
         AND jsonb_typeof(run.doc->'agent_spec')='object' AND run.doc#>>'{agent_spec,role}'<>'direct'
         AND run.doc#>>'{result,agent,summary}' IS NOT NULL
         AND NOT (starts_with(result.summary,'[yoloforge:publication-confirmed]')
             OR (strpos(result.summary,E'\n\n')>0 AND starts_with(regexp_replace(result.summary,E'^.*\n\n','','s'),
                 'Ergebnis automatisch im Projektordner bereitgestellt: '))
             OR (t.archive_metadata->>'status'='done' AND starts_with(result.summary,'[yoloforge:publication-prepared]'))) THEN false
    ELSE NOT EXISTS (SELECT 1 FROM questions q WHERE q.command_id=execution.id
                     AND q.data::jsonb->>'state'<>'answered')
END;
DROP TABLE stream_memberships;
ALTER TABLE streams ALTER COLUMN data SET NOT NULL,
    ADD CONSTRAINT streams_data_check CHECK(data IS JSON),
    DROP COLUMN revision,DROP COLUMN goal,DROP COLUMN runner_id,
    DROP COLUMN ownership_epoch,DROP COLUMN branch,DROP COLUMN status,DROP COLUMN created_ms,
    DROP COLUMN checkpoint_command,DROP COLUMN checkpoint_commit,
    DROP COLUMN checkpoint_sha256,DROP COLUMN checkpoint_bytes;
CREATE INDEX streams_archive_ticket_ids ON streams USING gin ((data::jsonb->'ticket_ids'));

-- This old schema cannot represent native NULs in its generated JSONB
-- projection. Refuse such a downgrade fixture rather than replace any bytes.
ALTER TABLE excerpts ADD COLUMN data text;
UPDATE excerpts e SET data=jsonb_build_object(
    'session_title',e.session_title,'activity',e.activity,'session_id',e.session_id,
    'revision',e.revision,'captured_unix_ms',e.captured_ms,'older_omitted',e.older_omitted,
    'messages',COALESCE((SELECT jsonb_agg(jsonb_build_object(
        'id',m.message_id,'kind',m.kind,'text',convert_from(m.content_utf8,'UTF8'),'truncated',m.truncated)
        ORDER BY m.position) FROM excerpt_messages m WHERE m.command_id=e.command_id),'[]'::jsonb))::text;
DROP TABLE excerpt_messages;
ALTER TABLE excerpts ALTER COLUMN data SET NOT NULL,
    ADD CONSTRAINT excerpts_data_check CHECK(data IS JSON),
    DROP COLUMN session_title,DROP COLUMN activity,DROP COLUMN session_id,
    DROP COLUMN revision,DROP COLUMN captured_ms,DROP COLUMN older_omitted;
CREATE FUNCTION factory_excerpt_metadata(document jsonb) RETURNS jsonb
LANGUAGE plpgsql IMMUTABLE STRICT PARALLEL SAFE AS $$
BEGIN
    RETURN jsonb_build_object('session_id',document->'session_id',
        'session_title',document->'session_title','captured_unix_ms',document->'captured_unix_ms');
END
$$;
ALTER TABLE excerpts ADD COLUMN snapshot_metadata jsonb
    GENERATED ALWAYS AS (factory_excerpt_metadata(data::jsonb)) STORED;
