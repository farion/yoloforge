-- Current stream membership and indexes.
CREATE INDEX streams_project_page ON streams(project_id,created_ms DESC,id DESC);
CREATE INDEX streams_runner ON streams(runner_id,status,id);
CREATE INDEX streams_unresolved_runner ON streams(runner_id)
    WHERE status NOT IN ('idle','completed');

-- This replaces Workstream.ticket_ids, not the existing live assignment in
-- stream_tickets. A historical membership can outlive that live assignment.
CREATE TABLE stream_memberships (
    stream_id text COLLATE "C" NOT NULL REFERENCES streams(id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    ticket_id text COLLATE "C" NOT NULL REFERENCES tickets(id) DEFERRABLE INITIALLY DEFERRED,
    PRIMARY KEY(stream_id,position)
);
CREATE INDEX stream_memberships_ticket ON stream_memberships(ticket_id,stream_id);
