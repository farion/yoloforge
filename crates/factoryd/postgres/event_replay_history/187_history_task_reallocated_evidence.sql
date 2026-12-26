ALTER TABLE history_task_reallocated_evidence ADD COLUMN IF NOT EXISTS ticket_requested_runner_present boolean;
ALTER TABLE history_task_reallocated_evidence ADD COLUMN IF NOT EXISTS ticket_requested_runner_value bytea;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_task_reallocated_evidence'::regclass AND conname='history_contract_f0a660823ee527b67159') THEN
        ALTER TABLE history_task_reallocated_evidence ADD CONSTRAINT history_contract_f0a660823ee527b67159 CHECK(ticket_requested_runner_present IS TRUE OR ticket_requested_runner_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_task_reallocated_evidence'::regclass AND conname='history_contract_48047445504d8b539216') THEN
        ALTER TABLE history_task_reallocated_evidence ADD CONSTRAINT history_contract_48047445504d8b539216 CHECK(ticket_requested_runner_present IS NOT TRUE OR ticket_requested_runner_value IS NOT NULL);
    END IF;
END; $$;
