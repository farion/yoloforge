CREATE TABLE session_interrupts (
    request_id TEXT PRIMARY KEY,
    command_id TEXT NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    settled BOOLEAN NOT NULL DEFAULT FALSE
);
CREATE UNIQUE INDEX session_interrupts_pending ON session_interrupts(command_id) WHERE NOT settled;
