-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_purge_evidence (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'PurgeEvidence' CHECK(history_kind='PurgeEvidence'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    ticket_id_present boolean,
    ticket_id_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT ticket_id_event_source OR (event_sequence IS NOT NULL AND ticket_id_present IS TRUE)),
    ticket_id_value bytea,
    CHECK(ticket_id_present IS TRUE OR ticket_id_value IS NULL),
    CHECK((NOT ticket_id_event_source OR ticket_id_value IS NULL) AND (ticket_id_present IS NOT TRUE OR ticket_id_event_source OR ticket_id_value IS NOT NULL)),
    commands_present boolean
);
