ALTER TABLE project_validation_runs ADD COLUMN script_started_ms bigint;
-- Older runners had no start handshake: every already claimed run consumes
-- its budget. Queued runs have not executed and remain deliverable.
UPDATE project_validation_runs SET script_started_ms=started_ms
    WHERE state<>'queued';
ALTER TABLE project_validation_runs ADD COLUMN start_protocol boolean NOT NULL DEFAULT false;
ALTER TABLE project_validation_runs ADD COLUMN lease_token text;
ALTER TABLE project_validation_runs ADD COLUMN repair_applied boolean NOT NULL DEFAULT false;
UPDATE project_validation_runs v SET repair_applied=true
    FROM project_integrations i,commands repair
    WHERE i.sequence=v.integration AND repair.id=v.repair_command
    AND repair.state='succeeded' AND i.resolution_oid IS DISTINCT FROM v.commit_oid
    AND i.resolution_oid IS NOT NULL;
-- Historical runs remain intact. A consumed attempt takes precedence over
-- queued retries. If older releases already executed several attempts, retain
-- the latest actual result rather than reviving an obsolete queued retry.
CREATE TABLE project_intent_checks (
    ticket_id text PRIMARY KEY REFERENCES tickets(id),
    run_id text NOT NULL REFERENCES project_validation_runs(id)
);
CREATE INDEX project_intent_checks_run ON project_intent_checks(run_id);
INSERT INTO project_intent_checks(ticket_id,run_id)
    SELECT DISTINCT ON (m.ticket_id) m.ticket_id,v.id
    FROM project_validation_runs v
    JOIN project_integrations i ON i.sequence=v.integration
    JOIN commands c ON c.id=i.command_id
    JOIN stream_memberships m ON m.stream_id=c.stream_id
    WHERE i.source LIKE 'intent/%'
    ORDER BY m.ticket_id,(v.state<>'queued') DESC,v.sequence DESC;
CREATE VIEW project_integration_check_runs AS
    SELECT DISTINCT i.sequence AS owner_integration,
        v.id,v.sequence,v.state,v.exit_code,v.repair_command,v.repair_applied
    FROM project_integrations i
    JOIN commands c ON c.id=i.command_id
    JOIN stream_memberships m ON m.stream_id=c.stream_id
    JOIN project_intent_checks budget ON budget.ticket_id=m.ticket_id
    JOIN project_validation_runs v ON v.id=budget.run_id
    WHERE i.source LIKE 'intent/%';
-- Only the retained run may continue; all other historical executions keep
-- their logs but no longer own a lease or a queued start.
UPDATE project_validation_runs v SET state='interrupted',
    finished_ms=COALESCE(finished_ms,started_ms)
    FROM project_integrations i WHERE i.sequence=v.integration
    AND i.source LIKE 'intent/%' AND v.state IN ('queued','running')
    AND NOT EXISTS(SELECT 1 FROM project_intent_checks budget WHERE budget.run_id=v.id);
-- Sync never waits for old validations, including conflict-resolution jobs.
UPDATE project_validation_runs v SET state='interrupted',
    finished_ms=COALESCE(finished_ms,started_ms)
    FROM project_integrations i WHERE i.sequence=v.integration
    AND i.source NOT LIKE 'intent/%' AND v.state IN ('queued','running');
