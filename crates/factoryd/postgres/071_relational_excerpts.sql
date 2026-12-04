-- Remove the JSON projection as well as the document; keep the existing PK,
-- rowid and command FK. Rust decodes and verifies legacy records once.
ALTER TABLE excerpts
    DROP COLUMN snapshot_metadata,
    ALTER COLUMN data DROP NOT NULL,
    DROP CONSTRAINT excerpts_data_check,
    ADD COLUMN session_title text,
    ADD COLUMN activity text,
    ADD COLUMN session_id text COLLATE "C",
    ADD COLUMN revision bigint CHECK(revision>0),
    ADD COLUMN captured_ms bigint CHECK(captured_ms>=0),
    ADD COLUMN older_omitted boolean;
DROP FUNCTION IF EXISTS factory_excerpt_metadata(jsonb);

CREATE TABLE excerpt_messages (
    command_id text COLLATE "C" NOT NULL REFERENCES excerpts(command_id) ON DELETE CASCADE,
    position smallint NOT NULL CHECK(position BETWEEN 0 AND 31),
    message_id text COLLATE "C" NOT NULL,
    kind text NOT NULL,
    -- Original UTF-8 message text, including native NUL bytes. This is not a
    -- serialized message/entity or an opaque JSON payload.
    content_utf8 bytea NOT NULL CHECK(octet_length(content_utf8)<=8192),
    truncated boolean NOT NULL,
    PRIMARY KEY(command_id,position),
    UNIQUE(command_id,message_id)
);
