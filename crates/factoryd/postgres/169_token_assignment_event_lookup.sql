-- Token ownership reconstruction needs only these historical references. Keep
-- them covered so live projection passes never fetch the event heap per row.
CREATE INDEX IF NOT EXISTS events_token_assignments ON events(kind,aggregate_id)
    INCLUDE(command_id,previous_command_id,previous_root_id)
    WHERE kind IN (
        'ticket.updated','task.routing_run','task.title_run','intent.draft_reset_requested',
        'task.retried','task.session_recovered','task.merger_recovered','task.workspace_requeued',
        'intent.action','implementation.restart','discussion.restart','discussion.implement');

-- Maintain the visibility map before tens of thousands of changed event rows
-- force this covered lookup back to heap reads on a busy installation.
ALTER TABLE events SET (
    autovacuum_vacuum_scale_factor=0.02,
    autovacuum_vacuum_insert_scale_factor=0.02,
    autovacuum_analyze_scale_factor=0.02);
