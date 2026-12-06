-- Integration milestones share the existing Git journal and its page cursor.
ALTER TABLE project_merger_git_operations
    ADD COLUMN integration_step text CHECK(integration_step IN
        ('handoff','factory_merged','conflict','target_confirmed','target_blocked')),
    ADD COLUMN commit_oid text CHECK(commit_oid ~ '^[0-9a-f]{40}([0-9a-f]{24})?$'),
    ADD COLUMN target_branch text,
    ADD COLUMN blocker text,
    ADD CHECK (integration_step IS NULL OR (integration_sequence IS NOT NULL AND commit_oid IS NOT NULL)),
    ADD CHECK ((blocker IS NOT NULL) = COALESCE(integration_step='target_blocked',false));

CREATE INDEX project_merger_git_legacy_page ON project_merger_git_operations(project_id,sequence DESC)
    WHERE integration_step IS NULL;
