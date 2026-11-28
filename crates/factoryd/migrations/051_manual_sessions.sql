CREATE TABLE IF NOT EXISTS manual_sessions (
    root_id TEXT PRIMARY KEY REFERENCES commands(id),
    stream_id TEXT NOT NULL UNIQUE REFERENCES streams(id),
    ticket_id TEXT NOT NULL REFERENCES tickets(id),
    held INTEGER NOT NULL,
    review_source TEXT REFERENCES commands(id)
);
CREATE TABLE IF NOT EXISTS manual_session_turns (
    command_id TEXT PRIMARY KEY REFERENCES commands(id),
    root_id TEXT NOT NULL REFERENCES manual_sessions(root_id)
);
PRAGMA user_version=51;
