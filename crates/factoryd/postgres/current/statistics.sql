-- Version 1 statistics projection. Relational sources remain authoritative.
-- Transactional outboxes also catch in-place corrections and survive restarts.
CREATE TABLE statistics_work (
    kind text NOT NULL CHECK(kind IN ('archive','command','intent_prompt','chat_prompt')),
    source text NOT NULL,
    revision bigserial NOT NULL,
    PRIMARY KEY(kind,source)
);
-- New ingress facts link accepted user requests to their conversation. Prompt
-- bodies remain solely in the existing request/input relations.
CREATE TABLE statistics_intent_prompts (
    request_id text NOT NULL REFERENCES requests(id) DEFERRABLE INITIALLY DEFERRED,
    ticket_id text NOT NULL REFERENCES tickets(id),
    created_ms bigint NOT NULL,
    PRIMARY KEY(request_id,ticket_id)
);
CREATE TABLE statistics_chat_prompts (
    request_id text NOT NULL REFERENCES requests(id) DEFERRABLE INITIALLY DEFERRED,
    direct_id text NOT NULL REFERENCES directs(id),
    created_ms bigint NOT NULL,
    PRIMARY KEY(request_id,direct_id)
);
CREATE TABLE statistics_event_cursor (
    singleton boolean PRIMARY KEY DEFAULT true CHECK(singleton),
    sequence bigint NOT NULL DEFAULT 0
);
INSERT INTO statistics_event_cursor VALUES(true,0);
CREATE TABLE statistics_projection (
    singleton boolean PRIMARY KEY DEFAULT true CHECK(singleton),
    version integer NOT NULL,
    archive_after bigint NOT NULL,
    command_after bigint NOT NULL,
    backfill_complete boolean NOT NULL,
    native_after bigint NOT NULL DEFAULT 0
);
INSERT INTO statistics_projection VALUES(true,1,0,0,false,0);
CREATE TABLE statistics_activity (
    command_id text PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
    sequence bigint NOT NULL,
    kind text,
    since_ms bigint NOT NULL
);
CREATE TABLE statistics_sources (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    scope_kind text NOT NULL CHECK(scope_kind IN ('intent','chat')),
    scope_id text NOT NULL,
    source text NOT NULL,
    source_order bigint NOT NULL,
    source_revision bigint NOT NULL,
    version integer NOT NULL,
    UNIQUE(scope_kind,scope_id,source)
);
CREATE TABLE statistics_values (
    source_id bigint NOT NULL REFERENCES statistics_sources(id) ON DELETE CASCADE,
    section text NOT NULL,
    metric text NOT NULL,
    dimension text NOT NULL,
    amount numeric NOT NULL,
    PRIMARY KEY(source_id,section,metric,dimension)
);
CREATE TABLE statistics_intervals (
    source_id bigint NOT NULL REFERENCES statistics_sources(id) ON DELETE CASCADE,
    position integer NOT NULL,
    kind text NOT NULL,
    start_ms bigint NOT NULL,
    end_ms bigint NOT NULL CHECK(end_ms>=start_ms),
    PRIMARY KEY(source_id,position)
);
CREATE TABLE statistics_files (
    source_id bigint NOT NULL REFERENCES statistics_sources(id) ON DELETE CASCADE,
    position integer NOT NULL,
    archive_sequence bigint REFERENCES archive_messages(sequence) ON DELETE CASCADE,
    native_event_id bigint,
    change_observed boolean,
    path text NOT NULL,
    file_type text NOT NULL,
    "binary" boolean NOT NULL,
    before_hash text,
    after_hash text,
    at_ms bigint NOT NULL,
    PRIMARY KEY(source_id,position),
    CONSTRAINT statistics_file_origin CHECK((archive_sequence IS NULL)<>(native_event_id IS NULL))
);
CREATE TABLE statistics_scopes (
    kind text NOT NULL,
    id text NOT NULL,
    version integer NOT NULL,
    updated_ms bigint NOT NULL,
    PRIMARY KEY(kind,id)
);
CREATE TABLE statistics_totals (
    scope_kind text NOT NULL,
    scope_id text NOT NULL,
    section text NOT NULL,
    metric text NOT NULL,
    dimension text NOT NULL,
    amount numeric NOT NULL,
    observations bigint NOT NULL DEFAULT 1,
    PRIMARY KEY(scope_kind,scope_id,section,metric,dimension),
    FOREIGN KEY(scope_kind,scope_id) REFERENCES statistics_scopes(kind,id) ON DELETE CASCADE
);
CREATE TABLE statistics_time_state (
    scope_kind text NOT NULL,
    scope_id text NOT NULL,
    kind text NOT NULL,
    observations bigint NOT NULL CHECK(observations>=0),
    elapsed_ms numeric NOT NULL CHECK(elapsed_ms>=0),
    PRIMARY KEY(scope_kind,scope_id,kind)
);
CREATE TABLE statistics_time_segments (
    scope_kind text NOT NULL,
    scope_id text NOT NULL,
    kind text NOT NULL,
    start_ms bigint NOT NULL,
    end_ms bigint NOT NULL CHECK(end_ms>start_ms),
    coverage bigint NOT NULL CHECK(coverage>0),
    PRIMARY KEY(scope_kind,scope_id,kind,start_ms)
);
CREATE INDEX statistics_time_overlap ON statistics_time_segments
    USING gist (int8range(start_ms,end_ms,'[)'));
CREATE TABLE statistics_file_work (
    scope_kind text NOT NULL,
    scope_id text NOT NULL,
    path text NOT NULL,
    PRIMARY KEY(scope_kind,scope_id,path)
);
CREATE TABLE statistics_notifications (
    scope_kind text NOT NULL,
    scope_id text NOT NULL,
    queued_ms bigint NOT NULL,
    updated_ms bigint NOT NULL,
    PRIMARY KEY(scope_kind,scope_id)
);
CREATE INDEX statistics_files_path ON statistics_files(path,source_id);
CREATE FUNCTION factory_statistics_archive_dirty() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO statistics_work(kind,source) VALUES('archive',NEW.sequence::text)
        ON CONFLICT(kind,source) DO UPDATE SET revision=excluded.revision;
    RETURN NEW;
END $$;
CREATE TRIGGER statistics_archive_dirty AFTER INSERT OR UPDATE ON archive_messages
    FOR EACH ROW EXECUTE FUNCTION factory_statistics_archive_dirty();
CREATE FUNCTION factory_statistics_command_dirty() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    INSERT INTO statistics_work(kind,source) VALUES('command',NEW.id)
        ON CONFLICT(kind,source) DO UPDATE SET revision=excluded.revision;
    RETURN NEW;
END $$;
CREATE TRIGGER statistics_command_dirty AFTER INSERT OR UPDATE ON commands
    FOR EACH ROW EXECUTE FUNCTION factory_statistics_command_dirty();
CREATE FUNCTION factory_statistics_validation_dirty() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO statistics_work(kind,source) VALUES('command',NEW.source_id),('command',NEW.reviewer_id)
        ON CONFLICT(kind,source) DO UPDATE SET revision=excluded.revision;
    RETURN NEW;
END $$;
CREATE TRIGGER statistics_validation_dirty AFTER INSERT OR UPDATE ON validations
    FOR EACH ROW EXECUTE FUNCTION factory_statistics_validation_dirty();
-- Historical sources are paged by statistics_projection cursors in the
-- background. Schema installation never enumerates or decodes their bodies.
-- Authoritative operation facts from the native durable session log. File
-- content is stored once here; derived file records retain only fingerprints.
CREATE TABLE statistics_native_sessions (
    command_id text NOT NULL REFERENCES commands(id),
    session_id text NOT NULL,
    parent_session_id text,
    observed_ms bigint NOT NULL DEFAULT 0,
    active_ms bigint NOT NULL DEFAULT 0,
    PRIMARY KEY(command_id,session_id)
);
CREATE INDEX statistics_native_sessions_session ON statistics_native_sessions(session_id);
CREATE TABLE statistics_native_events (
    id bigserial PRIMARY KEY,
    session_id text NOT NULL,
    sequence bigint NOT NULL,
    at_ms bigint NOT NULL,
    kind text NOT NULL,
    missing_files boolean NOT NULL,
    tool_id text,
    origin text NOT NULL,
    wait_id text,
    file_order bigint NOT NULL,
    fingerprint text NOT NULL,
    message_id text,
    command_id text NOT NULL,
    part integer NOT NULL DEFAULT 0 CHECK(part>=0),
    metric_version integer NOT NULL DEFAULT 0,
    UNIQUE(session_id,sequence,kind,origin,part),
    FOREIGN KEY(command_id,session_id) REFERENCES statistics_native_sessions(command_id,session_id)
);
CREATE INDEX statistics_native_tools ON statistics_native_events(session_id,tool_id) WHERE tool_id IS NOT NULL;
CREATE TABLE statistics_native_files (
    event_id bigint NOT NULL REFERENCES statistics_native_events(id) ON DELETE CASCADE,
    position bigint NOT NULL,
    path text NOT NULL,
    before_content bytea NOT NULL,
    after_content bytea NOT NULL,
    before_exists boolean NOT NULL,
    after_exists boolean NOT NULL,
    complete boolean NOT NULL,
    before_hash text, after_hash text, added bigint, removed bigint, "binary" boolean,
    PRIMARY KEY(event_id,position),
    CHECK(position>=0),
    CHECK(before_exists OR octet_length(before_content)=0),
    CHECK(after_exists OR octet_length(after_content)=0)
);
ALTER TABLE statistics_files ADD FOREIGN KEY(native_event_id) REFERENCES statistics_native_events(id) ON DELETE CASCADE;
CREATE TABLE statistics_native_activity (
    session_id text PRIMARY KEY,
    sequence bigint NOT NULL,
    kind text,
    since_ms bigint NOT NULL,
    sampled_ms bigint NOT NULL DEFAULT 0,
    executing boolean NOT NULL DEFAULT false,
    command_id text NOT NULL,
    observed_through bigint NOT NULL DEFAULT 0,
    FOREIGN KEY(command_id,session_id) REFERENCES statistics_native_sessions(command_id,session_id)
);
CREATE TABLE statistics_native_waits (
    session_id text NOT NULL REFERENCES statistics_native_activity(session_id) ON DELETE CASCADE,
    wait_id text NOT NULL,
    PRIMARY KEY(session_id,wait_id)
);
CREATE TABLE statistics_native_replay(
    event_id bigint PRIMARY KEY REFERENCES statistics_native_events(id) ON DELETE CASCADE
);
CREATE TABLE statistics_local_file_summaries(
    scope_kind text NOT NULL CHECK(scope_kind IN ('intent','chat')), scope_id text NOT NULL,
    runner_id text NOT NULL REFERENCES runner_identities(id), path text NOT NULL, revision numeric(20,0) NOT NULL,
    before_hash text NOT NULL, after_hash text NOT NULL, "binary" boolean NOT NULL,
    added bigint NOT NULL CHECK(added>=0), removed bigint NOT NULL CHECK(removed>=0),
    PRIMARY KEY(scope_kind,scope_id,runner_id,path)
);
CREATE INDEX statistics_local_file_endpoints ON statistics_local_file_summaries
    (scope_kind,scope_id,path,before_hash,after_hash,revision DESC,runner_id);
