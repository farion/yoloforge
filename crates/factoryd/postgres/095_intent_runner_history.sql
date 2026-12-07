ALTER TABLE history_ticket
    ADD COLUMN IF NOT EXISTS requested_runner_present boolean,
    ADD COLUMN IF NOT EXISTS requested_runner_value bytea
        CHECK (requested_runner_present IS TRUE OR requested_runner_value IS NULL);

DO $$
DECLARE name text;
BEGIN
    FOREACH name IN ARRAY ARRAY['history_task_edit', 'history_task_retry_evidence', 'history_task_reallocated_evidence'] LOOP
        EXECUTE format('ALTER TABLE %I ADD COLUMN IF NOT EXISTS ticket_requested_runner_present boolean,
            ADD COLUMN IF NOT EXISTS ticket_requested_runner_value bytea
                CHECK (ticket_requested_runner_present IS TRUE OR ticket_requested_runner_value IS NULL)', name);
    END LOOP;
END $$;
