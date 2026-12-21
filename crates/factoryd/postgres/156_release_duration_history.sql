-- Also installed before legacy history is normalized on a fresh database.
ALTER TABLE history_release
    ADD COLUMN IF NOT EXISTS finished_unix_ms_present boolean,
    ADD COLUMN IF NOT EXISTS finished_unix_ms_value numeric(20,0)
        CHECK ((finished_unix_ms_present IS TRUE OR finished_unix_ms_value IS NULL)
            AND (finished_unix_ms_present IS NOT TRUE OR finished_unix_ms_value IS NOT NULL)
            AND finished_unix_ms_value BETWEEN 0 AND 18446744073709551615);
