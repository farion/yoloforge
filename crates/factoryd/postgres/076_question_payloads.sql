-- Generated fixed native question relations; no generic object/array storage.
CREATE TABLE IF NOT EXISTS question_native (
    question_id text COLLATE "C" NOT NULL,
    native_id_present boolean CHECK(native_id_present IS NULL OR native_id_present),
    native_session_present boolean CHECK(native_session_present IS NULL OR native_session_present),
    title bytea,
    description bytea,
    fields_present boolean CHECK(fields_present IS NULL OR fields_present),
    legacy_questions_present boolean CHECK(legacy_questions_present IS NULL OR legacy_questions_present),
    state_present boolean CHECK(state_present IS NULL OR state_present),
    state_status bytea,
    state_message bytea,
    state_answer_present boolean CHECK(state_answer_present IS NULL OR state_answer_present),
    metadata_present boolean CHECK(metadata_present IS NULL OR metadata_present),
    metadata_kind bytea,
    metadata_tool_present boolean CHECK(metadata_tool_present IS NULL OR metadata_tool_present),
    metadata_tool_id bytea,
    metadata_tool_message_id bytea,
    factory_handoff_present boolean CHECK(factory_handoff_present IS NULL OR factory_handoff_present),
    handoff_requested_intent_id bytea,
    direct_intent_present boolean CHECK(direct_intent_present IS NULL OR direct_intent_present),
    direct_intent_title bytea,
    direct_intent_prompt bytea,
    direct_intent_enqueue boolean,
    permission_action bytea,
    resources_present boolean CHECK(resources_present IS NULL OR resources_present),
    save_present boolean CHECK(save_present IS NULL OR save_present),
    source_present boolean CHECK(source_present IS NULL OR source_present),
    source_type bytea,
    source_id bytea,
    source_message_id bytea,
    message bytea,
    clarification_ticket_id bytea,
    clarification_source_command bytea,
    clarification_stage bytea,
    CHECK((source_present IS NOT NULL)=(source_type IS NOT NULL)),
    CHECK((source_present IS NOT NULL)=(source_id IS NOT NULL)),
    CHECK((source_present IS NOT NULL)=(source_message_id IS NOT NULL)),
    CHECK(source_type=convert_to('tool','UTF8')),
    CHECK((direct_intent_present IS NOT NULL)=(direct_intent_title IS NOT NULL)),
    CHECK((direct_intent_present IS NOT NULL)=(direct_intent_prompt IS NOT NULL)),
    CHECK((direct_intent_present IS NOT NULL)=(direct_intent_enqueue IS NOT NULL)),
    CHECK(metadata_present IS NOT NULL OR (direct_intent_present IS NULL AND factory_handoff_present IS NULL AND metadata_kind IS NULL AND metadata_tool_present IS NULL)),
    CHECK((metadata_tool_present IS NOT NULL)=(metadata_tool_id IS NOT NULL)),
    CHECK((metadata_tool_present IS NOT NULL)=(metadata_tool_message_id IS NOT NULL)),
    CHECK((state_present IS NOT NULL)=(state_status IS NOT NULL)),
    CHECK(state_status IN (convert_to('pending','UTF8'),convert_to('answered','UTF8'),convert_to('cancelled','UTF8'))),
    CHECK((state_answer_present IS NOT NULL)=COALESCE(state_status=convert_to('answered','UTF8'),false)),
    CHECK(state_message IS NULL OR COALESCE(state_status=convert_to('cancelled','UTF8'),false)),
    CHECK(handoff_requested_intent_id IS NULL OR factory_handoff_present IS NOT NULL),
    PRIMARY KEY(question_id),
    FOREIGN KEY(question_id) REFERENCES questions(id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS question_form_fields (
    question_id text COLLATE "C" NOT NULL,
    field_position bigint NOT NULL CHECK(field_position>=0),
    field_key bytea NOT NULL,
    field_type bytea NOT NULL,
    title bytea,
    description bytea,
    required boolean,
    hidden boolean,
    conditions_present boolean CHECK(conditions_present IS NULL OR conditions_present),
    string_format bytea,
    min_length numeric(20,0) CHECK(min_length BETWEEN 0 AND 18446744073709551615),
    max_length numeric(20,0) CHECK(max_length BETWEEN 0 AND 18446744073709551615),
    pattern bytea,
    placeholder bytea,
    default_value_kind text CHECK(default_value_kind IN ('text','boolean','signed','unsigned','real','selections')),
    default_value_text_utf8 bytea,
    default_value_boolean boolean,
    default_value_signed bigint,
    default_value_unsigned numeric(20,0) CHECK(default_value_unsigned BETWEEN 0 AND 18446744073709551615),
    default_value_real double precision,
    CHECK((default_value_kind='text' AND default_value_text_utf8 IS NOT NULL AND default_value_boolean IS NULL AND default_value_signed IS NULL AND default_value_unsigned IS NULL AND default_value_real IS NULL) OR (default_value_kind='boolean' AND default_value_text_utf8 IS NULL AND default_value_boolean IS NOT NULL AND default_value_signed IS NULL AND default_value_unsigned IS NULL AND default_value_real IS NULL) OR (default_value_kind='signed' AND default_value_text_utf8 IS NULL AND default_value_boolean IS NULL AND default_value_signed IS NOT NULL AND default_value_unsigned IS NULL AND default_value_real IS NULL) OR (default_value_kind='unsigned' AND default_value_text_utf8 IS NULL AND default_value_boolean IS NULL AND default_value_signed IS NULL AND default_value_unsigned IS NOT NULL AND default_value_real IS NULL) OR (default_value_kind='real' AND default_value_text_utf8 IS NULL AND default_value_boolean IS NULL AND default_value_signed IS NULL AND default_value_unsigned IS NULL AND default_value_real IS NOT NULL) OR (default_value_kind='selections' AND default_value_text_utf8 IS NULL AND default_value_boolean IS NULL AND default_value_signed IS NULL AND default_value_unsigned IS NULL AND default_value_real IS NULL) OR (default_value_kind IS NULL AND default_value_text_utf8 IS NULL AND default_value_boolean IS NULL AND default_value_signed IS NULL AND default_value_unsigned IS NULL AND default_value_real IS NULL)),
    options_present boolean CHECK(options_present IS NULL OR options_present),
    custom boolean,
    minimum_kind text CHECK(minimum_kind IN ('text','boolean','signed','unsigned','real','selections')),
    minimum_text_utf8 bytea,
    minimum_boolean boolean,
    minimum_signed bigint,
    minimum_unsigned numeric(20,0) CHECK(minimum_unsigned BETWEEN 0 AND 18446744073709551615),
    minimum_real double precision,
    CHECK((minimum_kind='text' AND minimum_text_utf8 IS NOT NULL AND minimum_boolean IS NULL AND minimum_signed IS NULL AND minimum_unsigned IS NULL AND minimum_real IS NULL) OR (minimum_kind='boolean' AND minimum_text_utf8 IS NULL AND minimum_boolean IS NOT NULL AND minimum_signed IS NULL AND minimum_unsigned IS NULL AND minimum_real IS NULL) OR (minimum_kind='signed' AND minimum_text_utf8 IS NULL AND minimum_boolean IS NULL AND minimum_signed IS NOT NULL AND minimum_unsigned IS NULL AND minimum_real IS NULL) OR (minimum_kind='unsigned' AND minimum_text_utf8 IS NULL AND minimum_boolean IS NULL AND minimum_signed IS NULL AND minimum_unsigned IS NOT NULL AND minimum_real IS NULL) OR (minimum_kind='real' AND minimum_text_utf8 IS NULL AND minimum_boolean IS NULL AND minimum_signed IS NULL AND minimum_unsigned IS NULL AND minimum_real IS NOT NULL) OR (minimum_kind='selections' AND minimum_text_utf8 IS NULL AND minimum_boolean IS NULL AND minimum_signed IS NULL AND minimum_unsigned IS NULL AND minimum_real IS NULL) OR (minimum_kind IS NULL AND minimum_text_utf8 IS NULL AND minimum_boolean IS NULL AND minimum_signed IS NULL AND minimum_unsigned IS NULL AND minimum_real IS NULL)),
    maximum_kind text CHECK(maximum_kind IN ('text','boolean','signed','unsigned','real','selections')),
    maximum_text_utf8 bytea,
    maximum_boolean boolean,
    maximum_signed bigint,
    maximum_unsigned numeric(20,0) CHECK(maximum_unsigned BETWEEN 0 AND 18446744073709551615),
    maximum_real double precision,
    CHECK((maximum_kind='text' AND maximum_text_utf8 IS NOT NULL AND maximum_boolean IS NULL AND maximum_signed IS NULL AND maximum_unsigned IS NULL AND maximum_real IS NULL) OR (maximum_kind='boolean' AND maximum_text_utf8 IS NULL AND maximum_boolean IS NOT NULL AND maximum_signed IS NULL AND maximum_unsigned IS NULL AND maximum_real IS NULL) OR (maximum_kind='signed' AND maximum_text_utf8 IS NULL AND maximum_boolean IS NULL AND maximum_signed IS NOT NULL AND maximum_unsigned IS NULL AND maximum_real IS NULL) OR (maximum_kind='unsigned' AND maximum_text_utf8 IS NULL AND maximum_boolean IS NULL AND maximum_signed IS NULL AND maximum_unsigned IS NOT NULL AND maximum_real IS NULL) OR (maximum_kind='real' AND maximum_text_utf8 IS NULL AND maximum_boolean IS NULL AND maximum_signed IS NULL AND maximum_unsigned IS NULL AND maximum_real IS NOT NULL) OR (maximum_kind='selections' AND maximum_text_utf8 IS NULL AND maximum_boolean IS NULL AND maximum_signed IS NULL AND maximum_unsigned IS NULL AND maximum_real IS NULL) OR (maximum_kind IS NULL AND maximum_text_utf8 IS NULL AND maximum_boolean IS NULL AND maximum_signed IS NULL AND maximum_unsigned IS NULL AND maximum_real IS NULL)),
    min_items numeric(20,0) CHECK(min_items BETWEEN 0 AND 18446744073709551615),
    max_items numeric(20,0) CHECK(max_items BETWEEN 0 AND 18446744073709551615),
    url bytea,
    CHECK(field_type IN (convert_to('string','UTF8'),convert_to('number','UTF8'),convert_to('integer','UTF8'),convert_to('boolean','UTF8'),convert_to('multiselect','UTF8'),convert_to('external','UTF8'))),
    PRIMARY KEY(question_id,field_position),
    FOREIGN KEY(question_id) REFERENCES question_native(question_id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS question_form_options (
    question_id text COLLATE "C" NOT NULL,
    field_position bigint NOT NULL CHECK(field_position>=0),
    option_position bigint NOT NULL CHECK(option_position>=0),
    option_value bytea NOT NULL,
    label bytea,
    description bytea,
    PRIMARY KEY(question_id,field_position,option_position),
    FOREIGN KEY(question_id,field_position) REFERENCES question_form_fields(question_id,field_position) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS question_form_conditions (
    question_id text COLLATE "C" NOT NULL,
    field_position bigint NOT NULL CHECK(field_position>=0),
    condition_position bigint NOT NULL CHECK(condition_position>=0),
    dependency_key bytea NOT NULL,
    comparison bytea NOT NULL,
    expected_value_kind text NOT NULL CHECK(expected_value_kind IN ('text','boolean','signed','unsigned','real','selections')),
    expected_value_text_utf8 bytea,
    expected_value_boolean boolean,
    expected_value_signed bigint,
    expected_value_unsigned numeric(20,0) CHECK(expected_value_unsigned BETWEEN 0 AND 18446744073709551615),
    expected_value_real double precision,
    CHECK((expected_value_kind='text' AND expected_value_text_utf8 IS NOT NULL AND expected_value_boolean IS NULL AND expected_value_signed IS NULL AND expected_value_unsigned IS NULL AND expected_value_real IS NULL) OR (expected_value_kind='boolean' AND expected_value_text_utf8 IS NULL AND expected_value_boolean IS NOT NULL AND expected_value_signed IS NULL AND expected_value_unsigned IS NULL AND expected_value_real IS NULL) OR (expected_value_kind='signed' AND expected_value_text_utf8 IS NULL AND expected_value_boolean IS NULL AND expected_value_signed IS NOT NULL AND expected_value_unsigned IS NULL AND expected_value_real IS NULL) OR (expected_value_kind='unsigned' AND expected_value_text_utf8 IS NULL AND expected_value_boolean IS NULL AND expected_value_signed IS NULL AND expected_value_unsigned IS NOT NULL AND expected_value_real IS NULL) OR (expected_value_kind='real' AND expected_value_text_utf8 IS NULL AND expected_value_boolean IS NULL AND expected_value_signed IS NULL AND expected_value_unsigned IS NULL AND expected_value_real IS NOT NULL) OR (expected_value_kind='selections' AND expected_value_text_utf8 IS NULL AND expected_value_boolean IS NULL AND expected_value_signed IS NULL AND expected_value_unsigned IS NULL AND expected_value_real IS NULL) OR (expected_value_kind IS NULL AND expected_value_text_utf8 IS NULL AND expected_value_boolean IS NULL AND expected_value_signed IS NULL AND expected_value_unsigned IS NULL AND expected_value_real IS NULL)),
    CHECK(comparison IN (convert_to('eq','UTF8'),convert_to('neq','UTF8'))),
    CHECK(expected_value_kind<>'selections'),
    PRIMARY KEY(question_id,field_position,condition_position),
    FOREIGN KEY(question_id,field_position) REFERENCES question_form_fields(question_id,field_position) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS question_form_default_selections (
    question_id text COLLATE "C" NOT NULL,
    field_position bigint NOT NULL CHECK(field_position>=0),
    selection_position bigint NOT NULL CHECK(selection_position>=0),
    selection bytea NOT NULL,
    PRIMARY KEY(question_id,field_position,selection_position),
    FOREIGN KEY(question_id,field_position) REFERENCES question_form_fields(question_id,field_position) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS question_legacy_items (
    question_id text COLLATE "C" NOT NULL,
    question_position bigint NOT NULL CHECK(question_position>=0),
    header bytea,
    question_text bytea,
    multiple boolean,
    custom boolean,
    options_present boolean CHECK(options_present IS NULL OR options_present),
    PRIMARY KEY(question_id,question_position),
    FOREIGN KEY(question_id) REFERENCES question_native(question_id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS question_legacy_options (
    question_id text COLLATE "C" NOT NULL,
    question_position bigint NOT NULL CHECK(question_position>=0),
    option_position bigint NOT NULL CHECK(option_position>=0),
    label bytea NOT NULL,
    description bytea,
    PRIMARY KEY(question_id,question_position,option_position),
    FOREIGN KEY(question_id,question_position) REFERENCES question_legacy_items(question_id,question_position) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS question_permission_resources (
    question_id text COLLATE "C" NOT NULL,
    resource_position bigint NOT NULL CHECK(resource_position>=0),
    resource bytea NOT NULL,
    PRIMARY KEY(question_id,resource_position),
    FOREIGN KEY(question_id) REFERENCES question_native(question_id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS question_permission_save_patterns (
    question_id text COLLATE "C" NOT NULL,
    pattern_position bigint NOT NULL CHECK(pattern_position>=0),
    pattern bytea NOT NULL,
    PRIMARY KEY(question_id,pattern_position),
    FOREIGN KEY(question_id) REFERENCES question_native(question_id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS question_native_answers (
    question_id text COLLATE "C" NOT NULL,
    field_key_utf8 bytea NOT NULL,
    answer_value_kind text NOT NULL CHECK(answer_value_kind IN ('text','boolean','signed','unsigned','real','selections')),
    answer_value_text_utf8 bytea,
    answer_value_boolean boolean,
    answer_value_signed bigint,
    answer_value_unsigned numeric(20,0) CHECK(answer_value_unsigned BETWEEN 0 AND 18446744073709551615),
    answer_value_real double precision,
    CHECK((answer_value_kind='text' AND answer_value_text_utf8 IS NOT NULL AND answer_value_boolean IS NULL AND answer_value_signed IS NULL AND answer_value_unsigned IS NULL AND answer_value_real IS NULL) OR (answer_value_kind='boolean' AND answer_value_text_utf8 IS NULL AND answer_value_boolean IS NOT NULL AND answer_value_signed IS NULL AND answer_value_unsigned IS NULL AND answer_value_real IS NULL) OR (answer_value_kind='signed' AND answer_value_text_utf8 IS NULL AND answer_value_boolean IS NULL AND answer_value_signed IS NOT NULL AND answer_value_unsigned IS NULL AND answer_value_real IS NULL) OR (answer_value_kind='unsigned' AND answer_value_text_utf8 IS NULL AND answer_value_boolean IS NULL AND answer_value_signed IS NULL AND answer_value_unsigned IS NOT NULL AND answer_value_real IS NULL) OR (answer_value_kind='real' AND answer_value_text_utf8 IS NULL AND answer_value_boolean IS NULL AND answer_value_signed IS NULL AND answer_value_unsigned IS NULL AND answer_value_real IS NOT NULL) OR (answer_value_kind='selections' AND answer_value_text_utf8 IS NULL AND answer_value_boolean IS NULL AND answer_value_signed IS NULL AND answer_value_unsigned IS NULL AND answer_value_real IS NULL) OR (answer_value_kind IS NULL AND answer_value_text_utf8 IS NULL AND answer_value_boolean IS NULL AND answer_value_signed IS NULL AND answer_value_unsigned IS NULL AND answer_value_real IS NULL)),
    PRIMARY KEY(question_id,field_key_utf8),
    FOREIGN KEY(question_id) REFERENCES question_native(question_id) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS question_native_answer_selections (
    question_id text COLLATE "C" NOT NULL,
    selection_position bigint NOT NULL CHECK(selection_position>=0),
    field_key_utf8 bytea NOT NULL,
    selection bytea NOT NULL,
    PRIMARY KEY(question_id,selection_position,field_key_utf8),
    FOREIGN KEY(question_id,field_key_utf8) REFERENCES question_native_answers(question_id,field_key_utf8) ON DELETE CASCADE
);

-- SQL text is a display/search value only. The original UTF-8 bytes stay in
-- their authoritative columns. Match whole hex pairs, so a literal "\000"
-- and byte boundaries cannot be mistaken for a NUL byte.
CREATE OR REPLACE FUNCTION factory_native_text(value bytea) RETURNS text
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT convert_from(decode(regexp_replace(encode(value,'hex'),'00|(..)','\1','g'),'hex'),'UTF8')
$$;
CREATE INDEX IF NOT EXISTS question_native_clarification
    ON question_native(clarification_ticket_id,clarification_source_command,clarification_stage,question_id);
CREATE INDEX IF NOT EXISTS question_native_permission
    ON question_native(permission_action,question_id);
