-- Preserve the API's observed turn attention in immutable event/receipt history.
-- Live Direct attention remains a read-time projection, not a second mutable flag.
-- NULL presence retains the original shape of records written before this field.
ALTER TABLE history_direct
    ADD COLUMN decision_pending_present boolean,
    ADD COLUMN decision_pending_value boolean,
    ADD CHECK (decision_pending_present IS TRUE OR decision_pending_value IS NULL),
    ADD CHECK (decision_pending_present IS NOT TRUE OR decision_pending_value IS NOT NULL);
