-- Diagnostics belong to the command holding the FIFO, not to a duplicated
-- Direct/queue state. Admission and publication retry the same durable work.
CREATE TABLE direct_queue_retries (
    command_id TEXT PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
    error TEXT NOT NULL,
    retry_after_ms BIGINT NOT NULL
);
