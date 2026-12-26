CREATE TABLE history_chat_admin_grant_event (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'ChatAdminGrantEvent' CHECK(history_kind='ChatAdminGrantEvent'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    root_present boolean,
    root_value bytea,
    CHECK(root_present IS TRUE OR root_value IS NULL),
    CHECK(root_present IS NOT TRUE OR root_value IS NOT NULL),
    device_present boolean,
    device_value bytea,
    CHECK(device_present IS TRUE OR device_value IS NULL),
    CHECK(device_present IS NOT TRUE OR device_value IS NOT NULL),
    request_id_present boolean,
    request_id_value bytea,
    CHECK(request_id_present IS TRUE OR request_id_value IS NULL),
    CHECK(request_id_present IS NOT TRUE OR request_id_value IS NOT NULL),
    reason_present boolean,
    reason_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT reason_event_source OR (event_sequence IS NOT NULL AND reason_present IS TRUE)),
    reason_value bytea,
    CHECK(reason_present IS TRUE OR reason_value IS NULL),
    CHECK((NOT reason_event_source OR reason_value IS NULL) AND (reason_present IS NOT TRUE OR reason_event_source OR reason_value IS NOT NULL)),
    grant_present boolean,
    grant_revision_present boolean,
    grant_revision_value numeric(20,0),
    CHECK(grant_revision_present IS TRUE OR grant_revision_value IS NULL),
    CHECK(grant_revision_present IS NOT TRUE OR grant_revision_value IS NOT NULL),
    CHECK(grant_revision_value BETWEEN 0 AND 18446744073709551615),
    grant_permissions_present boolean
);
CREATE FUNCTION history_chat_admin_grant_event_sources_valid() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF (NEW.reason_event_source) AND NOT EXISTS(
        SELECT 1 FROM events e WHERE e.sequence=NEW.event_sequence AND (NOT NEW.reason_event_source OR e.reason IS NOT NULL)
    ) THEN
        RAISE EXCEPTION 'event/%: missing historical source for ChatAdminGrantEvent', NEW.event_sequence USING ERRCODE='23514';
    END IF;
    RETURN NEW;
END; $$;
CREATE TRIGGER historical_sources_present BEFORE INSERT OR UPDATE ON history_chat_admin_grant_event
FOR EACH ROW EXECUTE FUNCTION history_chat_admin_grant_event_sources_valid();
