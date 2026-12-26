-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_scheduler_blocked_evidence (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'SchedulerBlockedEvidence' CHECK(history_kind='SchedulerBlockedEvidence'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    reason_present boolean,
    reason_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT reason_event_source OR (event_sequence IS NOT NULL AND reason_present IS TRUE)),
    reason_value bytea,
    CHECK(reason_present IS TRUE OR reason_value IS NULL),
    CHECK((NOT reason_event_source OR reason_value IS NULL) AND (reason_present IS NOT TRUE OR reason_event_source OR reason_value IS NOT NULL)),
    missing_model_present boolean,
    missing_model_event_source boolean NOT NULL DEFAULT false,
    CHECK(NOT missing_model_event_source OR (event_sequence IS NOT NULL AND missing_model_present IS TRUE)),
    missing_model_value boolean,
    CHECK(missing_model_present IS TRUE OR missing_model_value IS NULL),
    CHECK((NOT missing_model_event_source OR missing_model_value IS NULL) AND (missing_model_present IS NOT TRUE OR missing_model_event_source OR missing_model_value IS NOT NULL))
);
