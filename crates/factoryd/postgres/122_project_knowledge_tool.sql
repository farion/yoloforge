ALTER TABLE tickets ADD COLUMN project_knowledge_enabled boolean NOT NULL DEFAULT false;
UPDATE tickets t SET project_knowledge_enabled=true FROM intent_project_knowledge k WHERE k.ticket_id=t.id;
ALTER TABLE tickets ALTER COLUMN project_knowledge_enabled SET DEFAULT true;

-- Old clients omitted false. Allow upgraded outboxes to replay those exact
-- legacy receipts, without conflating omitted and false in new requests.
ALTER TABLE requests ADD COLUMN legacy_knowledge_wire boolean NOT NULL DEFAULT true;
ALTER TABLE requests ALTER COLUMN legacy_knowledge_wire SET DEFAULT false;

-- The selection run is obsolete. Do not retain a queued controller job or
-- modify its historical prompt, results, input events or archived messages.
UPDATE commands c SET state='failed' FROM intent_project_knowledge k
    WHERE c.id=k.command_id AND c.state IN ('pending','accepted');
UPDATE tickets t SET status='implementation_queued',routing_note='Für eine neue Session eingereiht'
    FROM intent_project_knowledge k WHERE t.id=k.ticket_id AND NOT k.resolved
    AND NOT t.draft AND t.execution_command IS NULL
    AND t.status IN ('backlog','ready','dispatch_waiting','dispatch_blocked','dispatching')
    AND t.routing_note LIKE 'Projektwissen%';
DROP TABLE intent_project_knowledge_candidates;
DROP TABLE intent_project_knowledge;

CREATE TABLE project_knowledge_grants (
    command_id text COLLATE "C" PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
    registration_id text,
    token_hash bytea NOT NULL CHECK(octet_length(token_hash)=32),
    scope_hash bytea NOT NULL CHECK(octet_length(scope_hash)=32)
);

CREATE FUNCTION factory_expire_project_knowledge_grant() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM project_knowledge_grants WHERE command_id=NEW.id;
    RETURN NEW;
END;
$$;
CREATE TRIGGER expire_project_knowledge_grant AFTER UPDATE OF state ON commands
    FOR EACH ROW WHEN (OLD.state='accepted' AND NEW.state<>'accepted') EXECUTE FUNCTION factory_expire_project_knowledge_grant();
