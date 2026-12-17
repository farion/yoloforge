-- Preserve the API's observed turn attention in immutable event/receipt history.
-- Live Direct attention remains a read-time projection, not a second mutable flag.
-- NULL presence retains the original shape of records written before this field.
ALTER TABLE history_direct
    ADD COLUMN IF NOT EXISTS decision_pending_present boolean,
    ADD COLUMN IF NOT EXISTS decision_pending_value boolean;
ALTER TABLE history_direct
    DROP CONSTRAINT IF EXISTS direct_decision_pending_cells;
ALTER TABLE history_direct
    ADD CONSTRAINT direct_decision_pending_cells CHECK (
        (decision_pending_present IS TRUE AND decision_pending_value IS NOT NULL)
        OR (decision_pending_present IS NOT TRUE AND decision_pending_value IS NULL)
    );
