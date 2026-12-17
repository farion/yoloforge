-- Historical booleans use presence/value cells, not a bare protocol field.
-- Migration 128 added the bare column; retain any stored value while fixing
-- both upgraded databases and the legacy history import path.
ALTER TABLE history_queued_prompt_receipt
    ADD COLUMN IF NOT EXISTS continuation boolean,
    ADD COLUMN IF NOT EXISTS continuation_present boolean,
    ADD COLUMN IF NOT EXISTS continuation_value boolean;

UPDATE history_queued_prompt_receipt
SET continuation_present = true, continuation_value = continuation
WHERE continuation IS NOT NULL AND continuation_present IS NULL;

ALTER TABLE history_queued_prompt_receipt DROP COLUMN continuation;
ALTER TABLE history_queued_prompt_receipt
    DROP CONSTRAINT IF EXISTS queued_prompt_continuation_cells;
ALTER TABLE history_queued_prompt_receipt
    ADD CONSTRAINT queued_prompt_continuation_cells CHECK (
        (continuation_present IS TRUE AND continuation_value IS NOT NULL)
        OR (continuation_present IS NOT TRUE AND continuation_value IS NULL)
    );
