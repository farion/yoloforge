-- Bound root-history cursor reads to the requested command's index range.
-- Child histories already have archive_messages_child_sequence.
CREATE INDEX IF NOT EXISTS archive_messages_root_sequence
    ON archive_messages(command_id,sequence) WHERE child_session_id IS NULL;
