-- Bound capacity and deletion validation by their current stream/source keys.
-- No payload columns, duplicated ownership or persisted read projections.
CREATE INDEX IF NOT EXISTS scheduler_runs_stream_current
    ON scheduler_runs(stream_id) INCLUDE (agent_id,prepare_id);
CREATE INDEX IF NOT EXISTS events_aggregate_sequence
    ON events(aggregate_id,sequence DESC);
CREATE INDEX IF NOT EXISTS events_ticket_command_sequence
    ON events(command_id,sequence DESC) WHERE ticket_id=aggregate_id;
CREATE INDEX IF NOT EXISTS events_ticket_session_sequence
    ON events(requested_session_id,sequence DESC) WHERE ticket_id=aggregate_id;
