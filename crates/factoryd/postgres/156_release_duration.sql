-- Historical releases without a recorded finish retain NULL.
ALTER TABLE project_releases ADD COLUMN IF NOT EXISTS finished_ms numeric(20,0)
    CHECK (finished_ms >= started_ms AND finished_ms <= 18446744073709551615);
