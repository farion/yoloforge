-- Replace the stream document in place. Keep rowid, PKs, and existing FKs.
ALTER TABLE streams
    ALTER COLUMN data DROP NOT NULL,
    DROP CONSTRAINT streams_data_check,
    ADD COLUMN revision bigint CHECK(revision>0),
    ADD COLUMN goal text,
    ADD COLUMN runner_id text COLLATE "C",
    ADD COLUMN ownership_epoch bigint CHECK(ownership_epoch>=0),
    ADD COLUMN branch text,
    ADD COLUMN status text CHECK(status IN
        ('idle','queued','running','waiting_input','pausing','paused','blocked','review','completed','failed')),
    ADD COLUMN created_ms bigint CHECK(created_ms>=0),
    ADD COLUMN checkpoint_command text COLLATE "C" REFERENCES commands(id) DEFERRABLE INITIALLY DEFERRED,
    ADD COLUMN checkpoint_commit text,
    ADD COLUMN checkpoint_sha256 text,
    ADD COLUMN checkpoint_bytes bigint,
    ADD CONSTRAINT streams_checkpoint_pair CHECK(
        (checkpoint_command IS NULL AND checkpoint_commit IS NULL
            AND checkpoint_sha256 IS NULL AND checkpoint_bytes IS NULL)
        OR (checkpoint_command IS NOT NULL AND checkpoint_commit IS NOT NULL
            AND checkpoint_sha256 IS NOT NULL AND checkpoint_bytes IS NOT NULL AND checkpoint_bytes>=0));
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
