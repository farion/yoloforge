-- Snapshot the observed queue gate in immutable event/receipt history.
-- Live Direct queue gates remain derived from commands, prompts and publications.
-- Leave old presence cells NULL: absent observations must not be invented.
ALTER TABLE history_direct
    ADD COLUMN IF NOT EXISTS queue_wait_present boolean,
    ADD COLUMN IF NOT EXISTS queue_wait_kind_present boolean,
    ADD COLUMN IF NOT EXISTS queue_wait_kind_value bytea,
    ADD COLUMN IF NOT EXISTS queue_wait_detail_present boolean,
    ADD COLUMN IF NOT EXISTS queue_wait_detail_value bytea;
ALTER TABLE history_direct
    DROP CONSTRAINT IF EXISTS direct_queue_wait_kind_cells,
    DROP CONSTRAINT IF EXISTS direct_queue_wait_detail_cells;
ALTER TABLE history_direct
    ADD CONSTRAINT direct_queue_wait_kind_cells CHECK (
        (queue_wait_kind_present IS TRUE AND queue_wait_kind_value IS NOT NULL)
        OR (queue_wait_kind_present IS NOT TRUE AND queue_wait_kind_value IS NULL)
    ),
    ADD CONSTRAINT direct_queue_wait_detail_cells CHECK (
        (queue_wait_detail_present IS TRUE AND queue_wait_detail_value IS NOT NULL)
        OR (queue_wait_detail_present IS NOT TRUE AND queue_wait_detail_value IS NULL)
    );
