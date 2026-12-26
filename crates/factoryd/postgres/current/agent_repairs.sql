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
CREATE UNIQUE INDEX agent_repair_integration_command ON agent_repair_attempts(integration,command_id) WHERE integration IS NOT NULL;
CREATE INDEX agent_repair_command ON agent_repair_attempts(command_id);
CREATE TABLE agent_policy_stops (
    command_id text PRIMARY KEY REFERENCES commands(id),
    reason text NOT NULL
);
