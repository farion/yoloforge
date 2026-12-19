-- One durable automatic repair per originating task/failure, not per retry ID.
CREATE TABLE agent_repair_attempts (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    command_id text NOT NULL REFERENCES commands(id),
    ticket_id text REFERENCES tickets(id),
    release_id text REFERENCES project_releases(id),
    integration bigint REFERENCES project_integrations(sequence),
    authorization_sequence bigint REFERENCES events(sequence),
    CHECK (num_nonnulls(ticket_id,release_id,integration)=1)
);
CREATE UNIQUE INDEX agent_repair_intent_once ON agent_repair_attempts(ticket_id,COALESCE(authorization_sequence,0)) WHERE ticket_id IS NOT NULL;
CREATE UNIQUE INDEX agent_repair_release_once ON agent_repair_attempts(release_id,COALESCE(authorization_sequence,0)) WHERE release_id IS NOT NULL;
CREATE UNIQUE INDEX agent_repair_integration_once ON agent_repair_attempts(integration,COALESCE(authorization_sequence,0)) WHERE integration IS NOT NULL;
CREATE INDEX agent_repair_command ON agent_repair_attempts(command_id);
ALTER TABLE project_releases ADD COLUMN failure_kind text
    CHECK(failure_kind IN ('product','infrastructure'));
CREATE TABLE agent_policy_stops (
    command_id text PRIMARY KEY REFERENCES commands(id),
    reason text NOT NULL
);

-- Existing attempts consume the allowance too; deployment is not a retry.
INSERT INTO agent_repair_attempts(command_id,ticket_id)
SELECT DISTINCT ON (e.ticket_id) e.controller_id,e.ticket_id
FROM workspace_recoveries e JOIN commands c ON c.id=e.controller_id
ORDER BY e.ticket_id,(c.state IN ('pending','accepted')) DESC,c.rowid DESC
ON CONFLICT DO NOTHING;
INSERT INTO agent_repair_attempts(command_id,ticket_id)
SELECT DISTINCT ON (linked.ticket_id) c.id,linked.ticket_id
FROM commands c JOIN command_agents a ON a.command_id=c.id
JOIN stream_tickets linked ON linked.stream_id=c.stream_id
WHERE a.role='merger' AND a.merge_parent IS NOT NULL AND NOT a.direct_merge_prompt
ORDER BY linked.ticket_id,c.rowid
ON CONFLICT DO NOTHING;
INSERT INTO agent_repair_attempts(command_id,release_id)
SELECT q.command_id,q.release_id FROM project_engineer_requests q
WHERE q.command_id IS NOT NULL AND q.release_id IS NOT NULL
ON CONFLICT DO NOTHING;
INSERT INTO agent_repair_attempts(command_id,integration)
SELECT i.merger_command,i.sequence FROM project_integrations i
WHERE i.merger_command IS NOT NULL
ON CONFLICT DO NOTHING;
INSERT INTO agent_repair_attempts(command_id,integration)
SELECT DISTINCT ON (i.sequence) c.id,i.sequence FROM commands c
JOIN command_agents a ON a.command_id=c.id
JOIN project_integrations i ON i.sequence=substring(convert_from(a.prompt_utf8,'UTF8')
    FROM '^factory_personal_merge=([0-9]+) ')::bigint
WHERE a.role='merger'
ORDER BY i.sequence,c.rowid
ON CONFLICT DO NOTHING;
