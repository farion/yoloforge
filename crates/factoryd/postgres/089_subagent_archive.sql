CREATE TABLE archive_subagents (
    command_id TEXT NOT NULL REFERENCES commands(id),
    session_id TEXT NOT NULL,
    parent_session_id TEXT NOT NULL,
    title TEXT NOT NULL,
    complete BOOLEAN NOT NULL DEFAULT false,
    PRIMARY KEY (command_id, session_id),
    CHECK (session_id <> parent_session_id)
);
ALTER TABLE archive_messages ADD COLUMN child_session_id TEXT;
ALTER TABLE archive_messages ADD FOREIGN KEY (command_id, child_session_id)
    REFERENCES archive_subagents(command_id, session_id);
CREATE INDEX archive_messages_child_sequence ON archive_messages(command_id, child_session_id, sequence)
    WHERE child_session_id IS NOT NULL;
CREATE UNIQUE INDEX archive_messages_child_identity ON archive_messages(command_id, child_session_id, message_id)
    WHERE child_session_id IS NOT NULL;

CREATE TABLE direct_result_intents (
    direct_id TEXT PRIMARY KEY REFERENCES directs(id),
    ticket_id TEXT NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    snapshot_command_id TEXT REFERENCES commands(id)
);

CREATE UNIQUE INDEX direct_result_intents_ticket ON direct_result_intents(ticket_id);
CREATE TABLE direct_snapshot_bundles (
    command_id TEXT PRIMARY KEY REFERENCES checkpoint_bundles(command_id) ON DELETE CASCADE,
    commit_oid TEXT NOT NULL
);

CREATE TABLE direct_finish_proposals (
    direct_id TEXT PRIMARY KEY REFERENCES directs(id),
    question_id TEXT NOT NULL REFERENCES questions(id),
    action TEXT NOT NULL CHECK(action IN ('intent_with_changes','intent_without_changes','adopt','discard')),
    title TEXT NOT NULL,
    summary TEXT NOT NULL
);
