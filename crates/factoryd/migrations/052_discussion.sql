ALTER TABLE scheduler_runs ADD COLUMN discussion INTEGER NOT NULL DEFAULT 0;
CREATE INDEX IF NOT EXISTS stream_tickets_by_stream ON stream_tickets(stream_id);
PRAGMA user_version=52;
