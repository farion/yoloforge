-- Journal 20: preserve the historical absent/null/64-hex digest fingerprint.
-- Applied after creation of agent_executions during pre-19 conversion,
-- or directly to the already committed Journal19 schema.
ALTER TABLE agent_executions ADD COLUMN legacy_idle_result_fingerprint_present
    INTEGER NOT NULL DEFAULT 0 CHECK(legacy_idle_result_fingerprint_present IN (0,1));
ALTER TABLE agent_executions ADD COLUMN legacy_idle_result_fingerprint_value TEXT
    CHECK((legacy_idle_result_fingerprint_present=1 OR legacy_idle_result_fingerprint_value IS NULL)
        AND (legacy_idle_result_fingerprint_value IS NULL OR
            (typeof(legacy_idle_result_fingerprint_value)='text'
             AND length(legacy_idle_result_fingerprint_value)=64
             AND length(CAST(legacy_idle_result_fingerprint_value AS BLOB))=64
             AND legacy_idle_result_fingerprint_value NOT GLOB '*[^0-9a-fA-F]*')));
