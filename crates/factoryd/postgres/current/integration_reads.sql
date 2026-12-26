-- Revisions invalidate rebuildable observations; no timeline data is duplicated.
CREATE TABLE integration_read_revisions (
    integration bigint PRIMARY KEY REFERENCES project_integrations(sequence) ON DELETE CASCADE,
    revision bigserial NOT NULL
);
CREATE FUNCTION factory_integration_read_changed(id bigint) RETURNS void LANGUAGE plpgsql AS $$
DECLARE project text;
BEGIN
    SELECT project_id INTO project FROM project_integrations WHERE sequence=id;
    IF project IS NULL THEN RETURN; END IF;
    INSERT INTO integration_read_revisions(integration) VALUES(id)
        ON CONFLICT(integration) DO UPDATE SET revision=excluded.revision;
    PERFORM factory_background_enqueue('desktop',project);
END $$;
CREATE FUNCTION factory_integration_read_command(id text) RETURNS void LANGUAGE sql AS $$
    SELECT factory_integration_read_changed(selected.integration) FROM (
        SELECT i.sequence AS integration FROM project_integrations i
        LEFT JOIN command_agents a ON a.command_id=$1
        LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent
        WHERE i.command_id IN ($1,a.merge_source,parent.merge_source,a.approved_publication_source)
            OR i.merger_command=$1 OR i.merger_prepare=$1
        UNION SELECT integration FROM integration_merger_commands WHERE command_id=$1
    ) selected
$$;
CREATE FUNCTION factory_integration_read_source() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE previous bigint; current bigint;
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    IF TG_OP<>'INSERT' THEN
        EXECUTE format('SELECT ($1).%I',TG_ARGV[0]) INTO previous USING OLD;
    END IF;
    IF TG_OP<>'DELETE' THEN
        EXECUTE format('SELECT ($1).%I',TG_ARGV[0]) INTO current USING NEW;
    END IF;
    IF previous IS DISTINCT FROM current THEN PERFORM factory_integration_read_changed(previous); END IF;
    PERFORM factory_integration_read_changed(current);
    IF TG_TABLE_NAME='project_merger_git_operations' THEN
        IF TG_OP<>'INSERT' THEN
            PERFORM factory_integration_read_changed(g.integration_sequence)
                FROM project_merger_git_operations g WHERE g.batch_sequence IN (OLD.sequence,OLD.batch_sequence);
        END IF;
        IF TG_OP<>'DELETE' THEN
            PERFORM factory_integration_read_changed(g.integration_sequence)
                FROM project_merger_git_operations g WHERE g.batch_sequence IN (NEW.sequence,NEW.batch_sequence);
        END IF;
    END IF;
    IF TG_OP='DELETE' THEN RETURN OLD; ELSE RETURN NEW; END IF;
END $$;
CREATE TRIGGER integration_read_integration AFTER INSERT OR UPDATE OR DELETE ON project_integrations
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_source('sequence');
CREATE TRIGGER integration_read_validation AFTER INSERT OR UPDATE OR DELETE ON project_validation_runs
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_source('integration');
CREATE TRIGGER integration_read_ownership AFTER INSERT OR UPDATE OR DELETE ON integration_merger_commands
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_source('integration');
CREATE TRIGGER integration_read_handoff AFTER INSERT OR UPDATE OR DELETE ON project_handoffs
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_source('integration');
CREATE TRIGGER integration_read_git AFTER INSERT OR UPDATE OR DELETE ON project_merger_git_operations
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_source('integration_sequence');

CREATE FUNCTION factory_integration_read_git_source() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE previous bigint; current bigint;
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    IF TG_OP<>'INSERT' THEN previous:=OLD.operation_sequence; END IF;
    IF TG_OP<>'DELETE' THEN current:=NEW.operation_sequence; END IF;
    PERFORM factory_integration_read_changed(g.integration_sequence)
        FROM project_merger_git_operations g WHERE g.sequence IN (previous,current);
    IF TG_OP='DELETE' THEN RETURN OLD; ELSE RETURN NEW; END IF;
END $$;
CREATE TRIGGER integration_read_git_arguments AFTER INSERT OR UPDATE OR DELETE ON project_merger_git_arguments
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_git_source();
CREATE TRIGGER integration_read_git_output AFTER INSERT OR UPDATE OR DELETE ON project_merger_git_output
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_git_source();

CREATE FUNCTION factory_integration_read_command_source() RETURNS trigger LANGUAGE plpgsql AS $$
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
    IF previous IS DISTINCT FROM current THEN PERFORM factory_integration_read_command(previous); END IF;
    PERFORM factory_integration_read_command(current);
    IF TG_TABLE_NAME='command_agents' AND TG_OP<>'INSERT' THEN
        PERFORM factory_integration_read_command(OLD.merge_source);
        PERFORM factory_integration_read_command(OLD.approved_publication_source);
        PERFORM factory_integration_read_command(OLD.merge_parent);
    END IF;
    IF TG_TABLE_NAME='command_agents' THEN
        IF TG_OP='UPDATE' THEN
            IF OLD.continuation_root IS NOT DISTINCT FROM NEW.continuation_root THEN RETURN NEW; END IF;
        END IF;
        PERFORM factory_integration_read_changed(i.sequence)
            FROM project_integrations i JOIN project_mergers m ON m.project_id=i.project_id
            WHERE m.command_id IN (previous,current);
    END IF;
    IF TG_OP='DELETE' THEN RETURN OLD; ELSE RETURN NEW; END IF;
END $$;
CREATE TRIGGER integration_read_commands AFTER INSERT OR UPDATE OR DELETE ON commands
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_command_source('id');
CREATE TRIGGER integration_read_agents AFTER INSERT OR UPDATE OR DELETE ON command_agents
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_command_source('command_id');
CREATE TRIGGER integration_read_results AFTER INSERT OR UPDATE OR DELETE ON command_results
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_command_source('command_id');
CREATE TRIGGER integration_read_executions AFTER INSERT OR UPDATE OR DELETE ON factory_merger_executions
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_command_source('command_id');
CREATE TRIGGER integration_read_tickets AFTER INSERT OR UPDATE OR DELETE ON tickets
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_command_source('execution_command');

CREATE FUNCTION factory_integration_read_merger() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE previous text; current text; project text;
BEGIN
    IF TG_OP<>'INSERT' THEN
        SELECT COALESCE(a.continuation_root,c.id) INTO previous
            FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id WHERE c.id=OLD.command_id;
        project:=OLD.project_id;
    END IF;
    IF TG_OP<>'DELETE' THEN
        SELECT COALESCE(a.continuation_root,c.id) INTO current
            FROM commands c LEFT JOIN command_agents a ON a.command_id=c.id WHERE c.id=NEW.command_id;
        project:=NEW.project_id;
    END IF;
    IF previous IS DISTINCT FROM current THEN
        PERFORM factory_integration_read_changed(i.sequence) FROM project_integrations i WHERE i.project_id=project;
    END IF;
    IF TG_OP='DELETE' THEN RETURN OLD; ELSE RETURN NEW; END IF;
END $$;
CREATE TRIGGER integration_read_merger AFTER INSERT OR UPDATE OR DELETE ON project_mergers
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_merger();

CREATE FUNCTION factory_integration_read_name() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE previous_source text; current_source text; previous_project text; current_project text;
BEGIN
    IF TG_TABLE_NAME='runner_identities' THEN
        IF TG_OP='UPDATE' THEN
            IF (OLD.id,OLD.name) IS NOT DISTINCT FROM (NEW.id,NEW.name) THEN RETURN NEW; END IF;
        END IF;
        IF TG_OP<>'INSERT' THEN previous_source:='personal/'||OLD.id; END IF;
        IF TG_OP<>'DELETE' THEN current_source:='personal/'||NEW.id; END IF;
        PERFORM factory_integration_read_changed(i.sequence) FROM project_integrations i
            WHERE i.source IN (previous_source,current_source);
    ELSE
        IF TG_OP='UPDATE' THEN
            IF (OLD.project_id,OLD.desktop_id,OLD.name) IS NOT DISTINCT FROM
                (NEW.project_id,NEW.desktop_id,NEW.name) THEN RETURN NEW; END IF;
        END IF;
        IF TG_OP<>'INSERT' THEN previous_project:=OLD.project_id; previous_source:='desktop/'||OLD.desktop_id; END IF;
        IF TG_OP<>'DELETE' THEN current_project:=NEW.project_id; current_source:='desktop/'||NEW.desktop_id; END IF;
        PERFORM factory_integration_read_changed(i.sequence) FROM project_integrations i
            WHERE (i.project_id,i.source) IN ((previous_project,previous_source),(current_project,current_source));
    END IF;
    IF TG_OP='DELETE' THEN RETURN OLD; ELSE RETURN NEW; END IF;
END $$;
CREATE TRIGGER integration_read_runner_name AFTER INSERT OR UPDATE OR DELETE ON runner_identities
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_name();
CREATE TRIGGER integration_read_desktop_name AFTER INSERT OR UPDATE OR DELETE ON project_local_targets
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_name();

CREATE FUNCTION factory_integration_read_release_agent() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE previous_project text; current_project text;
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    IF TG_OP<>'INSERT' THEN previous_project:=OLD.project_id; END IF;
    IF TG_OP<>'DELETE' THEN current_project:=NEW.project_id; END IF;
    PERFORM factory_integration_read_changed(i.sequence) FROM project_integrations i
        WHERE i.project_id IN (previous_project,current_project) AND EXISTS(SELECT 1 FROM project_validation_runs v
            WHERE v.integration=i.sequence AND v.engineer_command IS NOT NULL);
    IF TG_OP='DELETE' THEN RETURN OLD; ELSE RETURN NEW; END IF;
END $$;
CREATE TRIGGER integration_read_release_agent AFTER INSERT OR UPDATE OR DELETE ON release_agents
    FOR EACH ROW EXECUTE FUNCTION factory_integration_read_release_agent();

INSERT INTO integration_read_revisions(integration) SELECT sequence FROM project_integrations;
SELECT factory_background_enqueue('desktop',project_id) FROM project_integrations GROUP BY project_id;
