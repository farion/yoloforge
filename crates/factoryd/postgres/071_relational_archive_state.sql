-- Primary archive status and supplemental archive blob metadata.
ALTER TABLE archive_status DROP CONSTRAINT IF EXISTS archive_status_data_check;
ALTER TABLE archive_status ALTER COLUMN data DROP NOT NULL;
ALTER TABLE archive_status
    ADD COLUMN session_id text,
    ADD COLUMN revision numeric(20,0) CHECK(revision BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN captured_ms numeric(20,0) CHECK(captured_ms BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN final_scan_complete boolean;
CREATE INDEX archive_status_final_scan ON archive_status(command_id) WHERE final_scan_complete;

ALTER TABLE archive_blobs DROP CONSTRAINT IF EXISTS archive_blobs_data_check;
ALTER TABLE archive_blobs ALTER COLUMN data DROP NOT NULL;
ALTER TABLE archive_blobs
    ADD COLUMN uri text,
    ADD COLUMN name text,
    ADD COLUMN mime text,
    ADD COLUMN message_id text,
    ADD COLUMN source_revision numeric(20,0) CHECK(source_revision BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN captured_ms numeric(20,0) CHECK(captured_ms BETWEEN 0 AND 18446744073709551615);
