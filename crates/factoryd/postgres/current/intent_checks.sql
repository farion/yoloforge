-- One durable budget per Intent, shared when a command implements several.
CREATE TABLE project_intent_checks (
    ticket_id text PRIMARY KEY REFERENCES tickets(id),
    run_id text NOT NULL REFERENCES project_validation_runs(id)
);
CREATE INDEX project_intent_checks_run ON project_intent_checks(run_id);
CREATE VIEW project_integration_check_runs AS
    SELECT DISTINCT i.sequence AS owner_integration,
        v.id,v.sequence,v.state,v.exit_code,v.repair_command,v.repair_applied
    FROM project_integrations i
    JOIN commands c ON c.id=i.command_id
    JOIN stream_memberships m ON m.stream_id=c.stream_id
    JOIN project_intent_checks budget ON budget.ticket_id=m.ticket_id
    JOIN project_validation_runs v ON v.id=budget.run_id
    WHERE i.source LIKE 'intent/%';
