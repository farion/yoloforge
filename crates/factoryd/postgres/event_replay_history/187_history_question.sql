ALTER TABLE history_question ADD COLUMN IF NOT EXISTS observed_unix_ms_present boolean;
ALTER TABLE history_question ADD COLUMN IF NOT EXISTS observed_unix_ms_value numeric(20,0);
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_question'::regclass AND conname='history_contract_cf80cf3fb079aa9943be') THEN
        ALTER TABLE history_question ADD CONSTRAINT history_contract_cf80cf3fb079aa9943be CHECK(observed_unix_ms_present IS TRUE OR observed_unix_ms_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_question'::regclass AND conname='history_contract_9985bfdbe6acbfa169bf') THEN
        ALTER TABLE history_question ADD CONSTRAINT history_contract_9985bfdbe6acbfa169bf CHECK(observed_unix_ms_present IS NOT TRUE OR observed_unix_ms_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_question'::regclass AND conname='history_contract_c349cfc31d26c496a45f') THEN
        ALTER TABLE history_question ADD CONSTRAINT history_contract_c349cfc31d26c496a45f CHECK(observed_unix_ms_value BETWEEN 0 AND 18446744073709551615);
    END IF;
END; $$;
