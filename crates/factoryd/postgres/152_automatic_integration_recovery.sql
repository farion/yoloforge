-- Integration conflict resolution continues until resolved, not once per
-- user authorization. Retain every attempt and its command relationship.
DROP INDEX agent_repair_integration_once;
CREATE UNIQUE INDEX agent_repair_integration_command
    ON agent_repair_attempts(integration,command_id) WHERE integration IS NOT NULL;
