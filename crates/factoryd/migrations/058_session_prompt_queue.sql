CREATE TABLE IF NOT EXISTS session_prompt_queue (
    sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    command_id TEXT NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    data TEXT NOT NULL CHECK(json_valid(data))
);
CREATE INDEX IF NOT EXISTS session_prompt_queue_command ON session_prompt_queue(command_id, sequence);
CREATE TABLE IF NOT EXISTS session_prompt_queue_seals (command_id TEXT PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE);
PRAGMA user_version=58;
