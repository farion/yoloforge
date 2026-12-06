-- Atomic preparation, also used immediately after the historical78 tables are
-- created. NULL presence flags preserve old events byte-for-byte on replay.
ALTER TABLE IF EXISTS tickets ADD COLUMN IF NOT EXISTS state_changed_ms bigint NOT NULL DEFAULT 0 CHECK(state_changed_ms>=0);
ALTER TABLE IF EXISTS history_ticket
  ADD COLUMN IF NOT EXISTS state_changed_unix_ms_present boolean,
  ADD COLUMN IF NOT EXISTS state_changed_unix_ms_value numeric(20,0)
    CHECK(state_changed_unix_ms_value BETWEEN 0 AND 18446744073709551615)
    CHECK((state_changed_unix_ms_present IS TRUE)=(state_changed_unix_ms_value IS NOT NULL));
ALTER TABLE IF EXISTS history_task_edit
  ADD COLUMN IF NOT EXISTS ticket_state_changed_unix_ms_present boolean,
  ADD COLUMN IF NOT EXISTS ticket_state_changed_unix_ms_value numeric(20,0)
    CHECK(ticket_state_changed_unix_ms_value BETWEEN 0 AND 18446744073709551615)
    CHECK((ticket_state_changed_unix_ms_present IS TRUE)=(ticket_state_changed_unix_ms_value IS NOT NULL));
ALTER TABLE IF EXISTS history_task_retry_evidence
  ADD COLUMN IF NOT EXISTS ticket_state_changed_unix_ms_present boolean,
  ADD COLUMN IF NOT EXISTS ticket_state_changed_unix_ms_value numeric(20,0)
    CHECK(ticket_state_changed_unix_ms_value BETWEEN 0 AND 18446744073709551615)
    CHECK((ticket_state_changed_unix_ms_present IS TRUE)=(ticket_state_changed_unix_ms_value IS NOT NULL));
ALTER TABLE IF EXISTS history_task_reallocated_evidence
  ADD COLUMN IF NOT EXISTS ticket_state_changed_unix_ms_present boolean,
  ADD COLUMN IF NOT EXISTS ticket_state_changed_unix_ms_value numeric(20,0)
    CHECK(ticket_state_changed_unix_ms_value BETWEEN 0 AND 18446744073709551615)
    CHECK((ticket_state_changed_unix_ms_present IS TRUE)=(ticket_state_changed_unix_ms_value IS NOT NULL));
