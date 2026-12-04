ALTER TABLE supervisor_policies
    ALTER COLUMN data DROP NOT NULL,
    DROP CONSTRAINT supervisor_policies_data_check,
    ADD COLUMN revision numeric(20,0) CHECK(revision BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN enabled boolean,
    ADD COLUMN remaining_evaluations bigint CHECK(remaining_evaluations BETWEEN 0 AND 4294967295),
    ADD COLUMN interval_seconds bigint CHECK(interval_seconds BETWEEN 0 AND 4294967295),
    ADD COLUMN next_ms numeric(20,0) CHECK(next_ms BETWEEN 0 AND 18446744073709551615);
CREATE INDEX supervisor_policies_due ON supervisor_policies(next_ms,project_id)
    WHERE enabled AND remaining_evaluations>0;
