ALTER TABLE history_task_retry_evidence ADD COLUMN IF NOT EXISTS ticket_requested_runner_present boolean;
ALTER TABLE history_task_retry_evidence ADD COLUMN IF NOT EXISTS ticket_requested_runner_value bytea;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_task_retry_evidence'::regclass AND conname='history_contract_27d95a26b812a9601e21') THEN
        ALTER TABLE history_task_retry_evidence ADD CONSTRAINT history_contract_27d95a26b812a9601e21 CHECK(ticket_requested_runner_present IS TRUE OR ticket_requested_runner_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_task_retry_evidence'::regclass AND conname='history_contract_fa29f1c3fd1e11e37cf0') THEN
        ALTER TABLE history_task_retry_evidence ADD CONSTRAINT history_contract_fa29f1c3fd1e11e37cf0 CHECK(ticket_requested_runner_present IS NOT TRUE OR ticket_requested_runner_value IS NOT NULL);
    END IF;
END; $$;
