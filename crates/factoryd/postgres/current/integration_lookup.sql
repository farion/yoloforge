-- Both subprocesses and milestones belong to the same integration timeline.
CREATE INDEX merger_git_integration ON project_merger_git_operations(project_id,integration_sequence,sequence DESC);
CREATE INDEX validation_integration_history ON project_validation_runs(integration,sequence DESC);
CREATE INDEX validation_commit_history ON project_validation_runs(commit_oid,sequence DESC);
CREATE INDEX integration_merger_owner ON project_integrations(merger_command) WHERE merger_command IS NOT NULL;
CREATE INDEX integration_prepare_owner ON project_integrations(merger_prepare) WHERE merger_prepare IS NOT NULL;

-- New arguments/output are inserted atomically with their owning operation.
-- Only later modifications need an additional notification.
CREATE TRIGGER integration_read_git_arguments AFTER UPDATE OR DELETE ON project_merger_git_arguments
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_git_source();
CREATE TRIGGER integration_read_git_output AFTER UPDATE OR DELETE ON project_merger_git_output
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_git_source();

CREATE OR REPLACE FUNCTION factory_integration_read_command_source() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE previous text; current text;
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    IF TG_TABLE_NAME='factory_merger_executions' AND TG_OP='UPDATE' THEN
        IF OLD.prompt_admitted IS NOT DISTINCT FROM NEW.prompt_admitted THEN RETURN NEW; END IF;
    END IF;
    IF TG_OP<>'INSERT' THEN
        EXECUTE format('SELECT ($1).%I',TG_ARGV[0]) INTO previous USING OLD;
    END IF;
    IF TG_OP<>'DELETE' THEN
        EXECUTE format('SELECT ($1).%I',TG_ARGV[0]) INTO current USING NEW;
    END IF;
    IF previous IS NOT NULL AND previous IS DISTINCT FROM current THEN
        PERFORM factory_integration_read_command(previous);
    END IF;
    IF current IS NOT NULL THEN PERFORM factory_integration_read_command(current); END IF;
    IF TG_TABLE_NAME='command_agents' AND TG_OP<>'INSERT' THEN
        IF OLD.merge_source IS NOT NULL THEN PERFORM factory_integration_read_command(OLD.merge_source); END IF;
        IF OLD.approved_publication_source IS NOT NULL THEN PERFORM factory_integration_read_command(OLD.approved_publication_source); END IF;
        IF OLD.merge_parent IS NOT NULL THEN PERFORM factory_integration_read_command(OLD.merge_parent); END IF;
    END IF;
    IF TG_OP='DELETE' THEN RETURN OLD; ELSE RETURN NEW; END IF;
END $$;
CREATE OR REPLACE TRIGGER integration_read_commands AFTER INSERT OR UPDATE OR DELETE ON commands
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_command_source('id');
CREATE OR REPLACE TRIGGER integration_read_agents AFTER INSERT OR UPDATE OR DELETE ON command_agents
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_command_source('command_id');
CREATE OR REPLACE TRIGGER integration_read_results AFTER INSERT OR UPDATE OR DELETE ON command_results
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_command_source('command_id');
CREATE OR REPLACE TRIGGER integration_read_executions AFTER INSERT OR UPDATE OR DELETE ON factory_merger_executions
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_command_source('command_id');
CREATE OR REPLACE TRIGGER integration_read_tickets AFTER INSERT OR UPDATE OR DELETE ON tickets
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_command_source('execution_command');
