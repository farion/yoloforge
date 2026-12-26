-- Historical job ownership is a relationship, not a read-time prompt parser.
-- One command repairs at most one integration; a retry creates another command.
CREATE TABLE integration_merger_commands (
    integration bigint NOT NULL REFERENCES project_integrations(sequence) ON DELETE CASCADE,
    command_id text COLLATE "C" NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    PRIMARY KEY(integration,command_id),
    UNIQUE(command_id)
);
