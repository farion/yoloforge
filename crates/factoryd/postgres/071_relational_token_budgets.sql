-- Exact unsigned limits: NUMERIC avoids narrowing valid u64 limits to bigint
-- or routing them through floating point. NULL means unlimited, zero does not.
ALTER TABLE token_budgets
    ALTER COLUMN data DROP NOT NULL,
    DROP CONSTRAINT IF EXISTS token_budgets_data_check,
    ADD COLUMN revision numeric(20,0) CHECK(revision BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN work_limit numeric(20,0) CHECK(work_limit BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN orchestration_limit numeric(20,0) CHECK(orchestration_limit BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN memory_limit numeric(20,0) CHECK(memory_limit BETWEEN 0 AND 18446744073709551615);
