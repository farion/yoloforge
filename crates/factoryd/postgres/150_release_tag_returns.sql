-- Tag delivery has its own receipt: returning a main commit never proves that
-- the release's tag objects were transferred. Existing executions recover once.
ALTER TABLE project_release_returns
    ADD COLUMN tags_returned boolean NOT NULL DEFAULT false;
