-- Current ordered Intent inputs and query indexes.
CREATE TABLE ticket_dependencies (
    ticket_id text COLLATE "C" NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    dependency_id text COLLATE "C" NOT NULL REFERENCES tickets(id) DEFERRABLE INITIALLY DEFERRED,
    PRIMARY KEY(ticket_id,position)
);
CREATE INDEX ticket_dependencies_target ON ticket_dependencies(dependency_id,ticket_id);
CREATE TABLE ticket_attachments (
    ticket_id text COLLATE "C" NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    kind text NOT NULL CHECK(kind IN ('image','file')),
    position bigint NOT NULL CHECK(position>=0),
    name text NOT NULL,
    mime text NOT NULL,
    blob_digest text COLLATE "C" NOT NULL REFERENCES input_blobs(digest),
    encoded_sha256 text COLLATE "C" NOT NULL CHECK(length(encoded_sha256)=64),
    PRIMARY KEY(ticket_id,kind,position)
);
CREATE INDEX ticket_attachments_blob ON ticket_attachments(blob_digest);
CREATE INDEX tickets_project_page ON tickets(project_id,created_ms DESC,id DESC);
CREATE INDEX tickets_global_page ON tickets(created_ms DESC,id DESC);
CREATE INDEX tickets_execution ON tickets(execution_command);
CREATE INDEX tickets_requested_session ON tickets(requested_session);
CREATE INDEX tickets_scheduler_candidates ON tickets(project_id,priority DESC,created_ms,id)
    WHERE NOT draft AND status IN ('backlog','ready');
CREATE INDEX scheduler_runs_pending_order ON scheduler_runs(COALESCE(rowid,-1),ticket_id)
    WHERE agent_id IS NULL;
CREATE INDEX tickets_relational_search ON tickets USING gin (to_tsvector('simple',
    key||' '||title||' '||COALESCE(intent_title,'')||' '||COALESCE(prompt,'')||' '||description));
