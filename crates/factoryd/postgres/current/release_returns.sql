-- One durable receipt per release. The commit and integration status belong
-- exclusively to project_integrations, not a second release-result document.
-- An existing row with neither integration nor error acknowledges an unchanged
-- checkout; its commit is already recorded by project_releases.checkout_commit.
CREATE TABLE project_release_returns (
    release_id text COLLATE "C" PRIMARY KEY REFERENCES project_releases(id) ON DELETE CASCADE,
    integration bigint UNIQUE REFERENCES project_integrations(sequence) ON DELETE CASCADE,
    error text CHECK (octet_length(error) <= 4000),
    retry_after_ms bigint NOT NULL DEFAULT 0 CHECK (retry_after_ms >= 0),
    tags_returned boolean NOT NULL DEFAULT false,
    tag_error text,
    CHECK (integration IS NULL OR error IS NULL)
);
CREATE INDEX project_releases_return_candidates ON project_releases(runner_id,rowid DESC)
    WHERE checkout_commit IS NOT NULL
      AND (status='succeeded' OR (status='failed' AND checkout_dirty IS NOT NULL));
