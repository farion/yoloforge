CREATE TABLE chat_checkout_sync (
    command_id text PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
    oid text CHECK(oid ~ '^[0-9a-f]{40}([0-9a-f]{24})?$'),
    error text CHECK(octet_length(error) BETWEEN 1 AND 16384 AND btrim(error)<>'')
);
ALTER TABLE project_local_targets ADD COLUMN error text CHECK(octet_length(error) BETWEEN 1 AND 16384 AND btrim(error)<>'');
ALTER TABLE project_local_targets ADD CONSTRAINT project_local_targets_error_phase CHECK(error IS NULL OR phase='unavailable');
CREATE TABLE chat_checkout_deliveries (
    command_id text NOT NULL REFERENCES chat_checkout_sync(command_id) ON DELETE CASCADE,
    desktop_id text NOT NULL,
    path text NOT NULL,
    PRIMARY KEY(command_id,desktop_id,path)
);
CREATE INDEX project_integrations_chat_result ON project_integrations(project_id,result_oid) WHERE status='integrated';
CREATE INDEX project_merger_git_chat_failure ON project_merger_git_operations(integration_sequence,sequence DESC)
    WHERE integration_step IS NULL AND (spawn_failed OR exit_code IS DISTINCT FROM 0);
