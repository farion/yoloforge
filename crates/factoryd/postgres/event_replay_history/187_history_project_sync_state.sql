ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_waiting_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_waiting_value numeric(20,0);
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_working_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_working_value boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_blocked_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_blocked_value boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_check_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_check_integration_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_check_integration_value numeric(20,0);
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_check_state_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_check_state_value bytea;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_check_exit_code_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_check_exit_code_value bigint;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_check_repair_command_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_check_repair_command_value bytea;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_check_repair_role_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_check_repair_role_value bytea;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_check_repair_state_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integration_check_repair_state_value bytea;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_waiting_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_waiting_value numeric(20,0);
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_working_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_working_value boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_blocked_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_blocked_value boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_check_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_check_integration_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_check_integration_value numeric(20,0);
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_check_state_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_check_state_value bytea;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_check_exit_code_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_check_exit_code_value bigint;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_check_repair_command_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_check_repair_command_value bytea;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_check_repair_role_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_check_repair_role_value bytea;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_check_repair_state_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS integrator_check_repair_state_value bytea;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS local_targets_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS local_targets_waiting_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS local_targets_waiting_value numeric(20,0);
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS local_targets_working_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS local_targets_working_value boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS local_targets_blocked_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS local_targets_blocked_value boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS local_targets_local_changes_present boolean;
ALTER TABLE history_project_sync_state ADD COLUMN IF NOT EXISTS local_targets_local_changes_value boolean;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_73e724eeb5941522580d') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_73e724eeb5941522580d CHECK(integration_waiting_present IS TRUE OR integration_waiting_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_54e0fa9a6bc025c194ec') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_54e0fa9a6bc025c194ec CHECK(integration_waiting_present IS NOT TRUE OR integration_waiting_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_7ed11fef7cf6ef961984') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_7ed11fef7cf6ef961984 CHECK(integration_waiting_value BETWEEN 0 AND 18446744073709551615);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_83bfb3d1602b931d140c') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_83bfb3d1602b931d140c CHECK(integration_working_present IS TRUE OR integration_working_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_92b8fc611a2e1642bc1f') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_92b8fc611a2e1642bc1f CHECK(integration_working_present IS NOT TRUE OR integration_working_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_9fdc7f7f9b8195473e6d') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_9fdc7f7f9b8195473e6d CHECK(integration_blocked_present IS TRUE OR integration_blocked_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_13b553fb25e327efbe55') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_13b553fb25e327efbe55 CHECK(integration_blocked_present IS NOT TRUE OR integration_blocked_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_ffa4a3edb7a211bbbcba') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_ffa4a3edb7a211bbbcba CHECK(integration_check_integration_present IS TRUE OR integration_check_integration_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_6215d08aeeb765a108e4') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_6215d08aeeb765a108e4 CHECK(integration_check_integration_present IS NOT TRUE OR integration_check_integration_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_76072911ad34411cd8c2') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_76072911ad34411cd8c2 CHECK(integration_check_integration_value BETWEEN 0 AND 18446744073709551615);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_1f6c334a51061edd9539') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_1f6c334a51061edd9539 CHECK(integration_check_state_present IS TRUE OR integration_check_state_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_39d2ebb41516570b4b49') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_39d2ebb41516570b4b49 CHECK(integration_check_state_present IS NOT TRUE OR integration_check_state_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_0b69708f42a957d184a4') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_0b69708f42a957d184a4 CHECK(integration_check_exit_code_present IS TRUE OR integration_check_exit_code_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_05dcec500152a955dfe6') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_05dcec500152a955dfe6 CHECK(integration_check_exit_code_present IS NOT TRUE OR integration_check_exit_code_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_58ee816e3e3687511f3e') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_58ee816e3e3687511f3e CHECK(integration_check_repair_command_present IS TRUE OR integration_check_repair_command_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_d10e7dae07ef3f0c62ab') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_d10e7dae07ef3f0c62ab CHECK(integration_check_repair_command_present IS NOT TRUE OR integration_check_repair_command_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_8e4251db76d18b6d69e6') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_8e4251db76d18b6d69e6 CHECK(integration_check_repair_role_present IS TRUE OR integration_check_repair_role_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_6f7cfcc0bc7f168d109c') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_6f7cfcc0bc7f168d109c CHECK(integration_check_repair_role_present IS NOT TRUE OR integration_check_repair_role_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_3c02590220a24ab77fba') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_3c02590220a24ab77fba CHECK(integration_check_repair_state_present IS TRUE OR integration_check_repair_state_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_2ce17e646859594b2cbf') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_2ce17e646859594b2cbf CHECK(integration_check_repair_state_present IS NOT TRUE OR integration_check_repair_state_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_fdb8ee5bd4b628c5829a') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_fdb8ee5bd4b628c5829a CHECK(integrator_waiting_present IS TRUE OR integrator_waiting_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_b6f16e0515206dc9adae') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_b6f16e0515206dc9adae CHECK(integrator_waiting_present IS NOT TRUE OR integrator_waiting_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_7a6d5179276e4240a772') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_7a6d5179276e4240a772 CHECK(integrator_waiting_value BETWEEN 0 AND 18446744073709551615);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_bfd6602bdd3d40bec0e9') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_bfd6602bdd3d40bec0e9 CHECK(integrator_working_present IS TRUE OR integrator_working_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_c73768a5337f3f633b75') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_c73768a5337f3f633b75 CHECK(integrator_working_present IS NOT TRUE OR integrator_working_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_33380c149b53d95926ce') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_33380c149b53d95926ce CHECK(integrator_blocked_present IS TRUE OR integrator_blocked_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_ab81ef244edf2084173b') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_ab81ef244edf2084173b CHECK(integrator_blocked_present IS NOT TRUE OR integrator_blocked_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_e7820afdd6ea78c95237') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_e7820afdd6ea78c95237 CHECK(integrator_check_integration_present IS TRUE OR integrator_check_integration_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_34c76e2c7f88402742fb') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_34c76e2c7f88402742fb CHECK(integrator_check_integration_present IS NOT TRUE OR integrator_check_integration_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_6980eb16b135e23d815a') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_6980eb16b135e23d815a CHECK(integrator_check_integration_value BETWEEN 0 AND 18446744073709551615);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_dae2ed7b3e574397b238') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_dae2ed7b3e574397b238 CHECK(integrator_check_state_present IS TRUE OR integrator_check_state_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_62a7c977fc2f9887d8ee') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_62a7c977fc2f9887d8ee CHECK(integrator_check_state_present IS NOT TRUE OR integrator_check_state_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_0751762e37a1ff4ecef4') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_0751762e37a1ff4ecef4 CHECK(integrator_check_exit_code_present IS TRUE OR integrator_check_exit_code_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_16c3683369a635a9ffef') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_16c3683369a635a9ffef CHECK(integrator_check_exit_code_present IS NOT TRUE OR integrator_check_exit_code_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_1772b5c35e78f50ab953') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_1772b5c35e78f50ab953 CHECK(integrator_check_repair_command_present IS TRUE OR integrator_check_repair_command_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_036dc9ecd333fc03ee66') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_036dc9ecd333fc03ee66 CHECK(integrator_check_repair_command_present IS NOT TRUE OR integrator_check_repair_command_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_6901c7e434702b0b727e') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_6901c7e434702b0b727e CHECK(integrator_check_repair_role_present IS TRUE OR integrator_check_repair_role_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_f421b02734f13e8280c1') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_f421b02734f13e8280c1 CHECK(integrator_check_repair_role_present IS NOT TRUE OR integrator_check_repair_role_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_7d5527369314cf1b4692') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_7d5527369314cf1b4692 CHECK(integrator_check_repair_state_present IS TRUE OR integrator_check_repair_state_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_7474499a43e66780f702') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_7474499a43e66780f702 CHECK(integrator_check_repair_state_present IS NOT TRUE OR integrator_check_repair_state_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_8075f7596def999cb001') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_8075f7596def999cb001 CHECK(local_targets_waiting_present IS TRUE OR local_targets_waiting_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_152632e7b25bc7acdf65') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_152632e7b25bc7acdf65 CHECK(local_targets_waiting_present IS NOT TRUE OR local_targets_waiting_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_aa00a7c8d41c4fb694ff') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_aa00a7c8d41c4fb694ff CHECK(local_targets_waiting_value BETWEEN 0 AND 18446744073709551615);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_066ca775a0e54a9301e6') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_066ca775a0e54a9301e6 CHECK(local_targets_working_present IS TRUE OR local_targets_working_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_33e9e51ae729524ee7ae') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_33e9e51ae729524ee7ae CHECK(local_targets_working_present IS NOT TRUE OR local_targets_working_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_5e8446c0db20b7f2df95') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_5e8446c0db20b7f2df95 CHECK(local_targets_blocked_present IS TRUE OR local_targets_blocked_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_06ef4cff82f8428f728e') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_06ef4cff82f8428f728e CHECK(local_targets_blocked_present IS NOT TRUE OR local_targets_blocked_value IS NOT NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_12e227ddb7d5dd5120e3') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_12e227ddb7d5dd5120e3 CHECK(local_targets_local_changes_present IS TRUE OR local_targets_local_changes_value IS NULL);
    END IF;
END; $$;
DO $$ BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conrelid='history_project_sync_state'::regclass AND conname='history_contract_9214a29712635ac32d34') THEN
        ALTER TABLE history_project_sync_state ADD CONSTRAINT history_contract_9214a29712635ac32d34 CHECK(local_targets_local_changes_present IS NOT TRUE OR local_targets_local_changes_value IS NOT NULL);
    END IF;
END; $$;
