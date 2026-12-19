-- Historical job ownership is a relationship, not a read-time prompt parser.
-- One command repairs at most one integration; a retry creates another command.
CREATE TABLE integration_merger_commands (
    integration bigint NOT NULL REFERENCES project_integrations(sequence) ON DELETE CASCADE,
    command_id text COLLATE "C" NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    PRIMARY KEY(integration,command_id),
    UNIQUE(command_id)
);

-- One-time conversion of the exact legacy transport prefix. Neither prompts
-- nor histories change. All future writes supply the relationship explicitly.
INSERT INTO integration_merger_commands(integration,command_id)
SELECT i.sequence,c.id FROM project_integrations i
JOIN factory_merger_executions e ON e.project_id=i.project_id
JOIN commands c ON c.id=e.command_id JOIN command_agents a ON a.command_id=c.id
WHERE a.role='merger'
    AND substring(a.prompt_utf8 from 1 for octet_length(convert_to('factory_personal_merge='||i.sequence::text||' ','UTF8')))
        =convert_to('factory_personal_merge='||i.sequence::text||' ','UTF8');
