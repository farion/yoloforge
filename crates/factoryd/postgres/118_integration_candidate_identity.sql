-- oid identifies the immutable submission receipt. resolution_oid pins the
-- current candidate, including while it awaits a repair or a rebase.
ALTER TABLE project_integrations DROP CONSTRAINT project_integrations_check;
ALTER TABLE project_integrations ADD CONSTRAINT project_integrations_candidate_check
    CHECK ((status <> 'proposed' OR resolution_oid IS NOT NULL)
        AND (status <> 'integrated' OR resolution_oid IS NULL));
