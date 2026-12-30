ALTER TABLE history_project ADD COLUMN IF NOT EXISTS cross_project_logs_present boolean;
ALTER TABLE history_project ADD COLUMN IF NOT EXISTS cross_project_logs_value boolean;
ALTER TABLE history_project ADD COLUMN IF NOT EXISTS profile_reasoning_variant_present boolean;
ALTER TABLE history_project ADD COLUMN IF NOT EXISTS profile_reasoning_variant_value bytea;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project'::regclass AND conname='history_contract_b321494b82974790aa00') THEN
        ALTER TABLE history_project ADD CONSTRAINT history_contract_b321494b82974790aa00 CHECK(cross_project_logs_present IS TRUE OR cross_project_logs_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project'::regclass AND conname='history_contract_d7133896d14fa2eadc6c') THEN
        ALTER TABLE history_project ADD CONSTRAINT history_contract_d7133896d14fa2eadc6c CHECK(cross_project_logs_present IS NOT TRUE OR cross_project_logs_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project'::regclass AND conname='history_contract_68c51df5cd9732ec4fb3') THEN
        ALTER TABLE history_project ADD CONSTRAINT history_contract_68c51df5cd9732ec4fb3 CHECK(profile_reasoning_variant_present IS TRUE OR profile_reasoning_variant_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project'::regclass AND conname='history_contract_3bec6bf2dc6c10d98517') THEN
        ALTER TABLE history_project ADD CONSTRAINT history_contract_3bec6bf2dc6c10d98517 CHECK(profile_reasoning_variant_present IS NOT TRUE OR profile_reasoning_variant_value IS NOT NULL);
    END IF;
END; $$;
