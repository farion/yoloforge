CREATE TABLE history_review_job (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'ReviewJob' CHECK(history_kind='ReviewJob'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    checkpoint_present boolean,
    checkpoint_command_id_present boolean,
    checkpoint_command_id_value bytea,
    CHECK(checkpoint_command_id_present IS TRUE OR checkpoint_command_id_value IS NULL),
    CHECK(checkpoint_command_id_present IS NOT TRUE OR checkpoint_command_id_value IS NOT NULL),
    checkpoint_commit_present boolean,
    checkpoint_commit_value bytea,
    CHECK(checkpoint_commit_present IS TRUE OR checkpoint_commit_value IS NULL),
    CHECK(checkpoint_commit_present IS NOT TRUE OR checkpoint_commit_value IS NOT NULL),
    checkpoint_bundle_sha256_present boolean,
    checkpoint_bundle_sha256_value bytea,
    CHECK(checkpoint_bundle_sha256_present IS TRUE OR checkpoint_bundle_sha256_value IS NULL),
    CHECK(checkpoint_bundle_sha256_present IS NOT TRUE OR checkpoint_bundle_sha256_value IS NOT NULL),
    checkpoint_bundle_bytes_present boolean,
    checkpoint_bundle_bytes_value numeric(20,0),
    CHECK(checkpoint_bundle_bytes_present IS TRUE OR checkpoint_bundle_bytes_value IS NULL),
    CHECK(checkpoint_bundle_bytes_present IS NOT TRUE OR checkpoint_bundle_bytes_value IS NOT NULL),
    CHECK(checkpoint_bundle_bytes_value BETWEEN 0 AND 18446744073709551615),
    target_branch_present boolean,
    target_branch_value bytea,
    CHECK(target_branch_present IS TRUE OR target_branch_value IS NULL),
    CHECK(target_branch_present IS NOT TRUE OR target_branch_value IS NOT NULL),
    target_commit_present boolean,
    target_commit_value bytea,
    CHECK(target_commit_present IS TRUE OR target_commit_value IS NULL),
    CHECK(target_commit_present IS NOT TRUE OR target_commit_value IS NOT NULL),
    test_command_present boolean,
    test_command_value bytea,
    CHECK(test_command_present IS TRUE OR test_command_value IS NULL),
    CHECK(test_command_present IS NOT TRUE OR test_command_value IS NOT NULL),
    review_command_present boolean,
    review_command_value bytea,
    CHECK(review_command_present IS TRUE OR review_command_value IS NULL),
    CHECK(review_command_present IS NOT TRUE OR review_command_value IS NOT NULL),
    candidate_commit_present boolean,
    candidate_commit_value bytea,
    CHECK(candidate_commit_present IS TRUE OR candidate_commit_value IS NULL),
    CHECK(candidate_commit_present IS NOT TRUE OR candidate_commit_value IS NOT NULL),
    kind_present boolean,
    kind_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT kind_event_source OR (event_sequence IS NOT NULL AND kind_present IS TRUE)),
    kind_value bytea,
    CHECK(kind_present IS TRUE OR kind_value IS NULL),
    CHECK((NOT kind_event_source OR kind_value IS NULL) AND (kind_present IS NOT TRUE OR kind_event_source OR kind_value IS NOT NULL))
);
CREATE FUNCTION history_review_job_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.kind_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.kind_event_source OR e.command_kind IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for ReviewJob', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_review_job
FOR EACH ROW EXECUTE FUNCTION history_review_job_sources_valid();
