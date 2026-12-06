-- Deliberate cutover: neither legacy history nor per-device reads are retained.
DROP TABLE notification_reads, notifications, android_push_delivered;

CREATE TABLE inbox_entries (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    case_key TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('question','answer_delivery','blocker','discussion','sync','error')),
    project_id TEXT NOT NULL REFERENCES projects(id),
    ticket_id TEXT REFERENCES tickets(id),
    question_id TEXT REFERENCES questions(id),
    root_id TEXT REFERENCES commands(id),
    release_id TEXT REFERENCES project_releases(id),
    created_ms BIGINT NOT NULL,
    seen BOOLEAN NOT NULL DEFAULT false,
    is_open BOOLEAN NOT NULL,
    archived BOOLEAN GENERATED ALWAYS AS (seen AND NOT is_open) STORED,
    summary TEXT NOT NULL CHECK (octet_length(summary)<=2048)
);
CREATE UNIQUE INDEX inbox_open_case ON inbox_entries(case_key) WHERE is_open;
CREATE INDEX inbox_page ON inbox_entries(archived,id DESC);
CREATE INDEX inbox_project_page ON inbox_entries(project_id,archived,id DESC);
CREATE INDEX inbox_open_ticket ON inbox_entries(ticket_id) WHERE is_open;

ALTER TABLE android_push_devices ADD COLUMN inbox_cursor BIGINT NOT NULL DEFAULT 0;
CREATE INDEX android_push_ready ON android_push_devices(sender,retry_after,id);
