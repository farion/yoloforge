-- The 187 bridge creates these relations with IF NOT EXISTS. Replaying it
-- after extending the embedded Project and model settings contracts
-- left existing tables unchanged. The history writer binds every column,
-- including absent fields on a queued message. NULL preserves that absence.
ALTER TABLE history_chat_admin_mutation_event
    ADD COLUMN IF NOT EXISTS operation_body_settings_reasoning_present boolean;
ALTER TABLE history_chat_admin_mutation_event_operation_b_0213ddcd748c
    ADD COLUMN IF NOT EXISTS details_present boolean;
ALTER TABLE history_chat_admin_mutation_receipt_result_accesses
    ADD COLUMN IF NOT EXISTS details_present boolean;
ALTER TABLE history_chat_admin_mutation_receipt
    ADD COLUMN IF NOT EXISTS result_reasoning_present boolean,
    ADD COLUMN IF NOT EXISTS result_profile_reasoning_variant_present boolean,
    ADD COLUMN IF NOT EXISTS result_profile_reasoning_variant_value bytea
        CHECK(result_profile_reasoning_variant_present IS TRUE OR result_profile_reasoning_variant_value IS NULL)
        CHECK(result_profile_reasoning_variant_present IS NOT TRUE OR result_profile_reasoning_variant_value IS NOT NULL),
    ADD COLUMN IF NOT EXISTS result_cross_project_logs_present boolean,
    ADD COLUMN IF NOT EXISTS result_cross_project_logs_value boolean
        CHECK(result_cross_project_logs_present IS TRUE OR result_cross_project_logs_value IS NULL)
        CHECK(result_cross_project_logs_present IS NOT TRUE OR result_cross_project_logs_value IS NOT NULL);
