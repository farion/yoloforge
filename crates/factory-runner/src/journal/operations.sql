CREATE TABLE operation_receipts (
    request_id TEXT PRIMARY KEY NOT NULL,
    command_id TEXT NOT NULL REFERENCES commands(id),
    kind TEXT NOT NULL CHECK(kind IN ('container_control','runtime_removal','compaction')),
    control_action TEXT CHECK(control_action IN ('pause','resume')),
    runtime_container TEXT,
    runtime_started_at TEXT,
    proof_daemon TEXT,
    proof_observed_ms TEXT CHECK(proof_observed_ms IS NULL OR
        (length(proof_observed_ms) BETWEEN 1 AND 20 AND proof_observed_ms NOT GLOB '*[^0-9]*'
        AND (proof_observed_ms='0' OR substr(proof_observed_ms,1,1)<>'0')
        AND (length(proof_observed_ms)<20 OR proof_observed_ms<='18446744073709551615'))),
    compaction_session TEXT,
    compaction_message TEXT,
    compaction_reason TEXT,
    compaction_revision TEXT CHECK(compaction_revision IS NULL OR
        (length(compaction_revision) BETWEEN 1 AND 20 AND compaction_revision NOT GLOB '*[^0-9]*'
        AND (compaction_revision='0' OR substr(compaction_revision,1,1)<>'0')
        AND (length(compaction_revision)<20 OR compaction_revision<='18446744073709551615'))),
    compaction_requested_state TEXT CHECK(compaction_requested_state IN
        ('requested','admitted','running','succeeded','failed','rejected','unknown','aborted')),
    compaction_requested_summary TEXT,
    compaction_attempted INTEGER CHECK(compaction_attempted IN (0,1)),
    compaction_observed_state TEXT CHECK(compaction_observed_state IN
        ('requested','admitted','running','succeeded','failed','rejected','unknown','aborted')),
    CHECK((proof_daemon IS NULL)=(proof_observed_ms IS NULL)),
    CHECK(
        (kind='container_control' AND control_action IS NOT NULL
            AND runtime_container IS NULL AND runtime_started_at IS NULL
            AND proof_daemon IS NULL AND proof_observed_ms IS NULL
            AND compaction_session IS NULL AND compaction_message IS NULL
            AND compaction_reason IS NULL AND compaction_revision IS NULL
            AND compaction_requested_state IS NULL AND compaction_requested_summary IS NULL
            AND compaction_attempted IS NULL AND compaction_observed_state IS NULL)
        OR
        (kind='runtime_removal' AND control_action IS NULL
            AND runtime_container IS NOT NULL AND runtime_started_at IS NOT NULL
            AND compaction_session IS NULL AND compaction_message IS NULL
            AND compaction_reason IS NULL AND compaction_revision IS NULL
            AND compaction_requested_state IS NULL AND compaction_requested_summary IS NULL
            AND compaction_attempted IS NULL AND compaction_observed_state IS NULL)
        OR
        (kind='compaction' AND control_action IS NULL
            AND runtime_container IS NULL AND runtime_started_at IS NULL
            AND proof_daemon IS NULL AND proof_observed_ms IS NULL
            AND compaction_session IS NOT NULL AND compaction_message IS NOT NULL
            AND compaction_reason IS NOT NULL AND compaction_revision IS NOT NULL
            AND compaction_requested_state IS NOT NULL AND compaction_requested_summary IS NOT NULL
            AND compaction_attempted IS NOT NULL AND compaction_observed_state IS NOT NULL)
    )
);
CREATE INDEX operation_receipts_command ON operation_receipts(command_id,request_id);
CREATE TRIGGER operation_receipt_identity BEFORE UPDATE ON operation_receipts
WHEN NEW.request_id IS NOT OLD.request_id OR NEW.command_id IS NOT OLD.command_id OR NEW.kind IS NOT OLD.kind
  OR NEW.control_action IS NOT OLD.control_action
  OR NEW.runtime_container IS NOT OLD.runtime_container OR NEW.runtime_started_at IS NOT OLD.runtime_started_at
  OR NEW.compaction_session IS NOT OLD.compaction_session OR NEW.compaction_message IS NOT OLD.compaction_message
  OR NEW.compaction_reason IS NOT OLD.compaction_reason OR NEW.compaction_revision IS NOT OLD.compaction_revision
  OR NEW.compaction_requested_state IS NOT OLD.compaction_requested_state
  OR NEW.compaction_requested_summary IS NOT OLD.compaction_requested_summary
  OR NEW.compaction_attempted<OLD.compaction_attempted
  OR (OLD.proof_daemon IS NOT NULL AND (NEW.proof_daemon IS NOT OLD.proof_daemon OR NEW.proof_observed_ms IS NOT OLD.proof_observed_ms))
  OR (OLD.compaction_observed_state IN ('succeeded','failed','rejected','aborted')
      AND NEW.compaction_observed_state IS NOT OLD.compaction_observed_state)
BEGIN
    SELECT RAISE(ABORT,'Operation identity and confirmed evidence are immutable');
END;
