-- Follow the inverse of expand_scope, including continuation siblings and
-- supervisor targets. Start at the changed endpoint, not all project history.
CREATE OR REPLACE FUNCTION factory_purge_touch(owner_id text, endpoints text[], hashes text[] DEFAULT '{}',
    old_key text DEFAULT NULL, old_project text DEFAULT NULL) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS(SELECT 1 FROM input_purges WHERE complete=0 AND prepared=0) THEN RETURN; END IF;
    WITH RECURSIVE related(id) AS (
        SELECT unnest(array_remove(endpoints,NULL)) COLLATE "C"
        UNION
        SELECT edge.id FROM related r CROSS JOIN LATERAL (
            SELECT continuation_root AS id FROM command_agents WHERE command_id=r.id AND continuation_root IS NOT NULL
            UNION ALL SELECT command_id FROM command_agents WHERE continuation_root=r.id
            UNION ALL SELECT target_command_id FROM supervisor_evaluations WHERE command_id=r.id
        ) edge
    -- Materialize just the endpoint IDs. Recursive cardinality estimates otherwise
    -- make a generic trigger plan read all commands and their attachments.
    ), scoped(id) AS MATERIALIZED (
        SELECT unnest(ARRAY(SELECT id FROM related)) COLLATE "C"
    ), keys(project_id,key) AS (
        SELECT old_project,old_key WHERE old_key IS NOT NULL
        UNION SELECT s.project_id,c.intent_key FROM scoped r JOIN commands c ON c.id=r.id
            JOIN streams s ON s.id=c.stream_id WHERE NULLIF(c.intent_key,'') IS NOT NULL
    ), digests(digest,project_id) AS (
        SELECT unnest(array_remove(hashes,NULL)),old_project
        UNION SELECT a.encoded_sha256,s.project_id FROM scoped r JOIN command_attachments a ON a.command_id=r.id
            JOIN commands c ON c.id=r.id JOIN streams s ON s.id=c.stream_id
    ), affected(ticket_id) AS (
        SELECT owner_id
        UNION SELECT ticket_id FROM input_purge_commands p JOIN scoped r ON r.id=p.command_id
        UNION SELECT ticket_id FROM intent_input_commands p JOIN scoped r ON r.id=p.command_id
        UNION SELECT t.id FROM tickets t JOIN scoped r ON t.execution_command=r.id OR t.requested_session=r.id
        UNION SELECT t.id FROM tickets t JOIN keys k ON k.project_id=t.project_id AND k.key=t.key
        UNION SELECT e.ticket_id FROM events e JOIN scoped r ON e.command_id=r.id OR e.requested_session_id=r.id
            WHERE e.ticket_id=e.aggregate_id
        UNION SELECT e.ticket_id FROM keys k JOIN events e ON e.project_id=k.project_id AND e.entity_key=k.key
            WHERE e.ticket_id=e.aggregate_id
        UNION SELECT a.ticket_id FROM digests d JOIN ticket_attachments a ON a.encoded_sha256=d.digest
            JOIN tickets t ON t.id=a.ticket_id AND t.project_id=d.project_id
        -- Probe the digest index first, including generic plans with no hashes.
        UNION SELECT e.aggregate_id FROM digests d
            JOIN events e ON e.sequence=ANY(ARRAY(SELECT h.sequence FROM event_input_hashes h WHERE h.digest=d.digest))
            JOIN tickets t ON t.id=e.aggregate_id AND t.project_id=d.project_id
    )
    UPDATE input_purges p SET input_version=input_version+1,checked_ms=0
        WHERE p.complete=0 AND p.prepared=0 AND p.ticket_id IN (SELECT ticket_id FROM affected);
END $$;

CREATE INDEX command_merge_source ON command_agents(merge_source,command_id) WHERE merge_source IS NOT NULL;
CREATE INDEX command_merge_parent ON command_agents(merge_parent,command_id) WHERE merge_parent IS NOT NULL;
CREATE INDEX command_publication_source ON command_agents(approved_publication_source,command_id)
    WHERE approved_publication_source IS NOT NULL;

-- Resolve a changed command's few possible sources before touching integrations.
CREATE OR REPLACE FUNCTION factory_integration_read_command(id text) RETURNS void LANGUAGE sql AS $$
    WITH sources AS (
        SELECT $1 AS command_id
        UNION ALL SELECT unnest(ARRAY[a.merge_source,parent.merge_source,a.approved_publication_source])
            FROM command_agents a LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent
            WHERE a.command_id=$1
    )
    SELECT factory_integration_read_changed(selected.integration) FROM (
        SELECT i.sequence AS integration FROM sources s JOIN project_integrations i ON i.command_id=s.command_id
        UNION SELECT sequence FROM project_integrations WHERE merger_command=$1 OR merger_prepare=$1
        UNION SELECT integration FROM integration_merger_commands WHERE command_id=$1
    ) selected
$$;
