CREATE TABLE history_intent_problem (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'IntentProblem' CHECK(history_kind='IntentProblem'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    ticket_id_present boolean,
    ticket_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT ticket_id_event_source OR (event_sequence IS NOT NULL AND ticket_id_present IS TRUE)),
    ticket_id_value bytea,
    CHECK(ticket_id_present IS TRUE OR ticket_id_value IS NULL),
    CHECK((NOT ticket_id_event_source OR ticket_id_value IS NULL) AND (ticket_id_present IS NOT TRUE OR ticket_id_event_source OR ticket_id_value IS NOT NULL)),
    command_id_present boolean,
    command_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT command_id_event_source OR (event_sequence IS NOT NULL AND command_id_present IS TRUE)),
    command_id_value bytea,
    CHECK(command_id_present IS TRUE OR command_id_value IS NULL),
    CHECK((NOT command_id_event_source OR command_id_value IS NULL) AND (command_id_present IS NOT TRUE OR command_id_event_source OR command_id_value IS NOT NULL)),
    reason_present boolean,
    reason_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT reason_event_source OR (event_sequence IS NOT NULL AND reason_present IS TRUE)),
    reason_value bytea,
    CHECK(reason_present IS TRUE OR reason_value IS NULL),
    CHECK((NOT reason_event_source OR reason_value IS NULL) AND (reason_present IS NOT TRUE OR reason_event_source OR reason_value IS NOT NULL)),
    solution_present boolean,
    solution_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT solution_event_source OR (event_sequence IS NOT NULL AND solution_present IS TRUE)),
    solution_value bytea,
    CHECK(solution_present IS TRUE OR solution_value IS NULL),
    CHECK((NOT solution_event_source OR solution_value IS NULL) AND (solution_present IS NOT TRUE OR solution_event_source OR solution_value IS NOT NULL)),
    mcp_present boolean,
    mcp_id_present boolean,
    mcp_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT mcp_id_event_source OR (event_sequence IS NOT NULL AND mcp_id_present IS TRUE)),
    mcp_id_value bytea,
    CHECK(mcp_id_present IS TRUE OR mcp_id_value IS NULL),
    CHECK((NOT mcp_id_event_source OR mcp_id_value IS NULL) AND (mcp_id_present IS NOT TRUE OR mcp_id_event_source OR mcp_id_value IS NOT NULL)),
    mcp_optional_present boolean,
    mcp_optional_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT mcp_optional_event_source OR (event_sequence IS NOT NULL AND mcp_optional_present IS TRUE)),
    mcp_optional_value boolean,
    CHECK(mcp_optional_present IS TRUE OR mcp_optional_value IS NULL),
    CHECK((NOT mcp_optional_event_source OR mcp_optional_value IS NULL) AND (mcp_optional_present IS NOT TRUE OR mcp_optional_event_source OR mcp_optional_value IS NOT NULL))
);
CREATE FUNCTION history_intent_problem_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.ticket_id_event_source OR NEW.command_id_event_source OR NEW.reason_event_source OR NEW.solution_event_source OR NEW.mcp_id_event_source OR NEW.mcp_optional_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.ticket_id_event_source OR e.ticket_id IS NOT NULL) AND (NOT NEW.command_id_event_source OR e.command_id IS NOT NULL) AND (NOT NEW.reason_event_source OR e.reason IS NOT NULL) AND (NOT NEW.solution_event_source OR e.solution IS NOT NULL) AND (NOT NEW.mcp_id_event_source OR e.mcp_blocker_id IS NOT NULL) AND (NOT NEW.mcp_optional_event_source OR e.mcp_blocker_optional IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for IntentProblem', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_intent_problem
FOR EACH ROW EXECUTE FUNCTION history_intent_problem_sources_valid();
