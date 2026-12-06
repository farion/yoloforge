CREATE TABLE intent_project_knowledge (
    ticket_id TEXT PRIMARY KEY REFERENCES tickets(id) ON DELETE CASCADE,
    command_id TEXT UNIQUE REFERENCES commands(id),
    resolved BOOLEAN NOT NULL DEFAULT false,
    context TEXT NOT NULL DEFAULT '' CHECK (octet_length(context) <= 8192)
);

CREATE TABLE intent_project_knowledge_candidates (
    ticket_id TEXT NOT NULL REFERENCES intent_project_knowledge(ticket_id) ON DELETE CASCADE,
    knowledge_id TEXT NOT NULL REFERENCES knowledge(id),
    position INTEGER NOT NULL CHECK (position >= 0),
    excerpt TEXT NOT NULL CHECK (octet_length(excerpt) <= 8192),
    PRIMARY KEY (ticket_id, knowledge_id),
    UNIQUE (ticket_id, position)
);

ALTER TABLE directs ADD COLUMN reference TEXT;
WITH numbers AS (
    SELECT id, row_number() OVER (PARTITION BY left(id, 6) ORDER BY created_ms, id) AS position
    FROM directs WHERE NOT release_agent
) UPDATE directs d SET reference='YOLO-' || CASE WHEN n.position=1 THEN left(d.id, 6) ELSE replace(d.id, '-', '') END
  FROM numbers n WHERE n.id=d.id;
CREATE UNIQUE INDEX direct_reference ON directs(reference) WHERE reference IS NOT NULL;
ALTER TABLE history_direct ADD COLUMN IF NOT EXISTS reference_present boolean,
    ADD COLUMN IF NOT EXISTS reference_value bytea,
    ADD CHECK ((reference_present IS TRUE) = (reference_value IS NOT NULL));
ALTER TABLE history_task_edit ADD COLUMN IF NOT EXISTS include_project_knowledge_present boolean,
    ADD COLUMN IF NOT EXISTS include_project_knowledge_value boolean,
    ADD CHECK ((include_project_knowledge_present IS TRUE) = (include_project_knowledge_value IS NOT NULL));
CREATE INDEX directs_project_archive_page ON directs(project_id,(state='archived'),created_ms DESC,id DESC)
    WHERE NOT release_agent;

CREATE INDEX project_integrations_memory ON project_integrations(project_id,sequence)
    WHERE status='integrated' AND command_id IS NOT NULL AND base_oid IS NOT NULL AND base_oid<>result_oid;
CREATE INDEX memory_project_observations ON memory_evaluations(knowledge_id)
    WHERE outcome='stored_project_observation';
ALTER TABLE inbox_entries DROP CONSTRAINT inbox_entries_kind_check;
ALTER TABLE inbox_entries ADD CHECK (kind IN ('question','answer_delivery','blocker','discussion','sync','error','runner_offline'));
CREATE INDEX inbox_open_runner_offline ON inbox_entries(id DESC) WHERE is_open AND kind='runner_offline';
