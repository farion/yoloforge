-- Relational normalization for questions, native archive messages, events and
-- idempotency request receipts. Zero JSON/JSONB columns, triggers or functions.

DROP INDEX IF EXISTS questions_list_state;
ALTER TABLE questions DROP CONSTRAINT IF EXISTS questions_data_check;
ALTER TABLE questions ALTER COLUMN data DROP NOT NULL;
ALTER TABLE questions
    ADD COLUMN session_id text,
    ADD COLUMN revision numeric(20,0) CHECK(revision BETWEEN 1 AND 18446744073709551615),
    ADD COLUMN state text CHECK(state IN ('pending','answer_queued','answered','rejected','unknown')),
    ADD COLUMN answer_request text COLLATE "C",
    ADD COLUMN orchestration_note text,
    ADD COLUMN title text,
    ADD COLUMN description text,
    ADD COLUMN first_field_title text,
    ADD COLUMN first_header text,
    ADD COLUMN first_question text,
    ADD COLUMN clarification_ticket_id text COLLATE "C",
    ADD COLUMN clarification_source_command text COLLATE "C",
    ADD COLUMN clarification_stage text,
    ADD COLUMN clarification_answer text,
    ADD COLUMN permission_action text,
    ADD COLUMN answer_decision text,
    ADD COLUMN direct_intent_title text,
    ADD COLUMN direct_intent_prompt text,
    ADD COLUMN direct_intent_enqueue boolean,
    ADD COLUMN has_attachment boolean;
CREATE INDEX questions_list_state ON questions(state,rowid DESC);
CREATE INDEX questions_command_state ON questions(command_id,state,rowid DESC);
CREATE INDEX questions_clarifications ON questions(clarification_ticket_id,clarification_stage,state,rowid DESC)
    WHERE clarification_ticket_id IS NOT NULL;
CREATE TABLE question_payload_nodes (
    question_id text COLLATE "C" NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
    node_id integer NOT NULL CHECK(node_id>=0),
    parent_id integer,
    key_utf8 bytea,
    array_index integer CHECK(array_index>=0),
    value_kind text NOT NULL CHECK(value_kind IN ('null','bool','int','uint','float','text','array','object')),
    bool_value boolean,
    int_value bigint,
    uint_value numeric(20,0) CHECK(uint_value BETWEEN 0 AND 18446744073709551615),
    float_value double precision,
    text_utf8 bytea,
    PRIMARY KEY(question_id,node_id)
);
CREATE TABLE question_answer_nodes (
    question_id text COLLATE "C" NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
    node_id integer NOT NULL CHECK(node_id>=0),
    parent_id integer,
    key_utf8 bytea,
    array_index integer CHECK(array_index>=0),
    value_kind text NOT NULL CHECK(value_kind IN ('null','bool','int','uint','float','text','array','object')),
    bool_value boolean,
    int_value bigint,
    uint_value numeric(20,0) CHECK(uint_value BETWEEN 0 AND 18446744073709551615),
    float_value double precision,
    text_utf8 bytea,
    PRIMARY KEY(question_id,node_id)
);

DROP TRIGGER IF EXISTS archive_message_usage_update ON archive_messages;
DROP TABLE IF EXISTS archive_message_usage;
DROP FUNCTION IF EXISTS factory_update_archive_usage();
DROP FUNCTION IF EXISTS factory_archive_usage(jsonb);
ALTER TABLE archive_messages DROP CONSTRAINT IF EXISTS archive_messages_data_check;
ALTER TABLE archive_messages ALTER COLUMN data DROP NOT NULL;
ALTER TABLE archive_messages
    ADD COLUMN estimated_bytes integer CHECK(estimated_bytes>=0),
    ADD COLUMN message_type text,
    ADD COLUMN created_ms bigint,
    ADD COLUMN completed boolean,
    ADD COLUMN provider_id bytea,
    ADD COLUMN model_id bytea,
    ADD COLUMN cost_usd double precision,
    ADD COLUMN tokens_present boolean,
    ADD COLUMN tokens_input numeric(20,0) CHECK(tokens_input BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN tokens_output numeric(20,0) CHECK(tokens_output BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN tokens_reasoning numeric(20,0) CHECK(tokens_reasoning BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN tokens_cache_read numeric(20,0) CHECK(tokens_cache_read BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN tokens_cache_write numeric(20,0) CHECK(tokens_cache_write BETWEEN 0 AND 18446744073709551615),
    ADD COLUMN location_switched boolean,
    ADD COLUMN has_inline_attachment boolean;
CREATE INDEX archive_messages_location_switch ON archive_messages(command_id,sequence) WHERE location_switched;
CREATE TABLE archive_message_file_refs (
    sequence bigint NOT NULL REFERENCES archive_messages(sequence) ON DELETE CASCADE,
    position integer NOT NULL CHECK(position>=0),
    uri text NOT NULL,
    name text NOT NULL,
    mime text NOT NULL,
    PRIMARY KEY(sequence,position)
);
CREATE TABLE archive_message_nodes (
    sequence bigint NOT NULL REFERENCES archive_messages(sequence) ON DELETE CASCADE,
    node_id integer NOT NULL CHECK(node_id>=0),
    parent_id integer,
    key_utf8 bytea,
    array_index integer CHECK(array_index>=0),
    value_kind text NOT NULL CHECK(value_kind IN ('null','bool','int','uint','float','text','array','object')),
    bool_value boolean,
    int_value bigint,
    uint_value numeric(20,0) CHECK(uint_value BETWEEN 0 AND 18446744073709551615),
    float_value double precision,
    text_utf8 bytea,
    PRIMARY KEY(sequence,node_id)
);

DROP INDEX IF EXISTS events_failed_command_activity;
DROP INDEX IF EXISTS events_failed_command_metadata;
DROP INDEX IF EXISTS events_release_failure_list;
ALTER TABLE events DROP CONSTRAINT IF EXISTS events_payload_check;
ALTER TABLE events DROP COLUMN IF EXISTS snapshot_metadata;
ALTER TABLE events ALTER COLUMN payload DROP NOT NULL;
ALTER TABLE events
    ADD COLUMN project_id text COLLATE "C",
    ADD COLUMN ticket_id text COLLATE "C",
    ADD COLUMN command_id text COLLATE "C",
    ADD COLUMN source_command_id text COLLATE "C",
    ADD COLUMN reviewer_id text COLLATE "C",
    ADD COLUMN previous_command_id text COLLATE "C",
    ADD COLUMN previous_root_id text COLLATE "C",
    ADD COLUMN retry_of_command_id text COLLATE "C",
    ADD COLUMN requested_session_id text COLLATE "C",
    ADD COLUMN entity_key text,
    ADD COLUMN entity_state text,
    ADD COLUMN command_kind text,
    ADD COLUMN agent_role text,
    ADD COLUMN agent_phase text,
    ADD COLUMN direct_merge boolean,
    ADD COLUMN action text,
    ADD COLUMN outcome text,
    ADD COLUMN reason text,
    ADD COLUMN solution text,
    ADD COLUMN mcp_blocker_id text COLLATE "C",
    ADD COLUMN mcp_blocker_optional boolean,
    ADD COLUMN bool_flag boolean,
    ADD COLUMN boot_machine text COLLATE "C",
    ADD COLUMN boot_id text COLLATE "C",
    ADD COLUMN has_attachment boolean,
    ADD COLUMN runner_id text COLLATE "C";
CREATE INDEX events_failed_command_activity ON events(aggregate_id,created_unix_ms)
    WHERE kind='command.updated' AND entity_state='failed';
CREATE INDEX events_accepted_command_activity ON events(aggregate_id)
    WHERE entity_state='accepted';
CREATE INDEX events_release_failure_list ON events(sequence DESC,project_id)
    WHERE kind='release.finished' AND entity_state='failed';
CREATE INDEX events_supervisor_target ON events(source_command_id,sequence DESC)
    WHERE kind='supervisor.evaluation' AND source_command_id IS NOT NULL;
CREATE TABLE event_input_hashes (
    sequence bigint NOT NULL REFERENCES events(sequence) ON DELETE CASCADE,
    digest text COLLATE "C" NOT NULL,
    PRIMARY KEY(sequence,digest)
);
CREATE TABLE event_nodes (
    sequence bigint NOT NULL REFERENCES events(sequence) ON DELETE CASCADE,
    node_id integer NOT NULL CHECK(node_id>=0),
    parent_id integer,
    key_utf8 bytea,
    array_index integer CHECK(array_index>=0),
    value_kind text NOT NULL CHECK(value_kind IN ('null','bool','int','uint','float','text','array','object')),
    bool_value boolean,
    int_value bigint,
    uint_value numeric(20,0) CHECK(uint_value BETWEEN 0 AND 18446744073709551615),
    float_value double precision,
    text_utf8 bytea,
    PRIMARY KEY(sequence,node_id)
);

DROP INDEX IF EXISTS requests_scope_ids;
ALTER TABLE requests DROP COLUMN IF EXISTS scope_ids;
ALTER TABLE requests DROP CONSTRAINT IF EXISTS requests_response_check;
ALTER TABLE requests ALTER COLUMN response DROP NOT NULL;
ALTER TABLE requests ADD COLUMN has_attachment boolean;
CREATE TABLE request_scopes (
    request_id text COLLATE "C" NOT NULL REFERENCES requests(id) ON DELETE CASCADE,
    scope_id text COLLATE "C" NOT NULL,
    PRIMARY KEY(request_id,scope_id)
);
CREATE INDEX request_scopes_lookup ON request_scopes(scope_id,request_id);
CREATE TABLE request_nodes (
    request_id text COLLATE "C" NOT NULL REFERENCES requests(id) ON DELETE CASCADE,
    node_id integer NOT NULL CHECK(node_id>=0),
    parent_id integer,
    key_utf8 bytea,
    array_index integer CHECK(array_index>=0),
    value_kind text NOT NULL CHECK(value_kind IN ('null','bool','int','uint','float','text','array','object')),
    bool_value boolean,
    int_value bigint,
    uint_value numeric(20,0) CHECK(uint_value BETWEEN 0 AND 18446744073709551615),
    float_value double precision,
    text_utf8 bytea,
    PRIMARY KEY(request_id,node_id)
);
