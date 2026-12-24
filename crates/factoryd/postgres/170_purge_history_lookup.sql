-- Deletion preparation needs distinct ownership references, not every repeated
-- progress event. Cover the scoped lookup without reading the full event heap.
CREATE INDEX IF NOT EXISTS events_purge_history
    ON events(aggregate_id,ticket_id,project_id,entity_key,command_id)
    WHERE ticket_id IS NOT NULL AND project_id IS NOT NULL;
