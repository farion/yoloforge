-- One native order fact per message, never per content revision.
-- changed_sequence shares the archive UPDATE cursor namespace, not its order.
CREATE TABLE archive_conversation_messages (
    command_id text COLLATE "C" NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    child_id text COLLATE "C" NOT NULL DEFAULT '',
    message_id text COLLATE "C" NOT NULL,
    identity_sequence bigint NOT NULL REFERENCES archive_messages(sequence) ON DELETE CASCADE,
    content_sequence bigint NOT NULL REFERENCES archive_messages(sequence) ON DELETE CASCADE,
    PRIMARY KEY(command_id,child_id,message_id)
);
INSERT INTO archive_conversation_messages
    SELECT command_id,COALESCE(child_session_id,''),message_id,MIN(sequence),MAX(sequence)
    FROM archive_messages GROUP BY command_id,child_session_id,message_id;
CREATE INDEX archive_conversation_identity ON archive_conversation_messages(message_id);
CREATE TABLE archive_conversation_order (
    root_id text COLLATE "C" NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    child_id text COLLATE "C" NOT NULL DEFAULT '',
    message_id text COLLATE "C" NOT NULL,
    native_position bigint NOT NULL CHECK(native_position>=0 AND native_position<2147483647),
    after_native boolean NOT NULL DEFAULT false,
    captured_order boolean NOT NULL DEFAULT false,
    changed_sequence bigint NOT NULL UNIQUE,
    PRIMARY KEY(root_id,child_id,message_id)
);
CREATE INDEX archive_conversation_order_updates ON archive_conversation_order(root_id,child_id,changed_sequence);
CREATE INDEX archive_conversation_native_order ON archive_conversation_order(root_id,child_id,native_position,after_native,message_id);
CREATE TABLE archive_order_repairs (
    root_id text COLLATE "C" NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    child_id text COLLATE "C" NOT NULL DEFAULT '',
    retry_after_ms bigint NOT NULL DEFAULT 0,
    last_error text NOT NULL DEFAULT '',
    PRIMARY KEY(root_id,child_id)
);
INSERT INTO archive_order_repairs(root_id,child_id)
    SELECT DISTINCT COALESCE(ca.continuation_root,a.command_id),COALESCE(a.child_session_id,'')
    FROM archive_messages a JOIN command_agents ca ON ca.command_id=a.command_id;
