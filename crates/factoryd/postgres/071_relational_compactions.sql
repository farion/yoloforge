-- Preserve the existing request/command keys and row identity in place.
ALTER TABLE compactions
    ALTER COLUMN data DROP NOT NULL,
    DROP CONSTRAINT compactions_data_check,
    ADD COLUMN session_id text,
    ADD COLUMN message_id text,
    ADD COLUMN reason text,
    ADD COLUMN revision numeric(20,0) CHECK(revision BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN state text CHECK(state IN ('requested','admitted','running','succeeded',
        'failed','rejected','unknown','aborted')),
    ADD COLUMN summary text;
CREATE INDEX compaction_latest ON compactions(command_id,rowid DESC NULLS LAST,request_id DESC);
