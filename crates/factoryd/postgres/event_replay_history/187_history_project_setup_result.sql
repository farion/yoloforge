ALTER TABLE history_project_setup_result ADD COLUMN IF NOT EXISTS project_cross_project_logs_present boolean;
ALTER TABLE history_project_setup_result ADD COLUMN IF NOT EXISTS project_cross_project_logs_value boolean;
ALTER TABLE history_project_setup_result ADD COLUMN IF NOT EXISTS project_profile_reasoning_variant_present boolean;
ALTER TABLE history_project_setup_result ADD COLUMN IF NOT EXISTS project_profile_reasoning_variant_value bytea;
ALTER TABLE history_project_setup_result ADD COLUMN IF NOT EXISTS command_agent_spec_profile_reasoning_variant_present boolean;
ALTER TABLE history_project_setup_result ADD COLUMN IF NOT EXISTS command_agent_spec_profile_reasoning_variant_value bytea;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_setup_result'::regclass AND conname='history_contract_23b039a885f341fd36d9') THEN
        ALTER TABLE history_project_setup_result ADD CONSTRAINT history_contract_23b039a885f341fd36d9 CHECK(project_cross_project_logs_present IS TRUE OR project_cross_project_logs_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_setup_result'::regclass AND conname='history_contract_5c8d62df45b48434a6be') THEN
        ALTER TABLE history_project_setup_result ADD CONSTRAINT history_contract_5c8d62df45b48434a6be CHECK(project_cross_project_logs_present IS NOT TRUE OR project_cross_project_logs_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_setup_result'::regclass AND conname='history_contract_b7b3644aea89863cd6bb') THEN
        ALTER TABLE history_project_setup_result ADD CONSTRAINT history_contract_b7b3644aea89863cd6bb CHECK(project_profile_reasoning_variant_present IS TRUE OR project_profile_reasoning_variant_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_setup_result'::regclass AND conname='history_contract_92f9fde598697f44a70f') THEN
        ALTER TABLE history_project_setup_result ADD CONSTRAINT history_contract_92f9fde598697f44a70f CHECK(project_profile_reasoning_variant_present IS NOT TRUE OR project_profile_reasoning_variant_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_setup_result'::regclass AND conname='history_contract_507b5178674c77da95ec') THEN
        ALTER TABLE history_project_setup_result ADD CONSTRAINT history_contract_507b5178674c77da95ec CHECK(command_agent_spec_profile_reasoning_variant_present IS TRUE OR command_agent_spec_profile_reasoning_variant_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_setup_result'::regclass AND conname='history_contract_42ca8e81aa1aeda74691') THEN
        ALTER TABLE history_project_setup_result ADD CONSTRAINT history_contract_42ca8e81aa1aeda74691 CHECK(command_agent_spec_profile_reasoning_variant_present IS NOT TRUE OR command_agent_spec_profile_reasoning_variant_value IS NOT NULL);
    END IF;
END; $$;
