-- Typed Runner question snapshot and reply receipts.
-- Every native payload attribute has a fixed column and every ordered domain
-- collection has its own relation. There is deliberately no object/array node
-- encoding and no second copy in command_nodes.

CREATE TABLE question_payloads (
    payload_id INTEGER PRIMARY KEY,
    command_id TEXT NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    origin TEXT NOT NULL CHECK(origin IN ('snapshot','reply')),
    origin_position INTEGER NOT NULL CHECK(origin_position>=0),
    -- The native id/session are owner identity. Only their presence is stored;
    -- the values come from question_snapshot_items or question_replies.
    native_id_present INTEGER CHECK(native_id_present IS NULL OR native_id_present=1),
    native_session_present INTEGER CHECK(native_session_present IS NULL OR native_session_present=1),
    title TEXT,
    description TEXT,
    fields_present INTEGER CHECK(fields_present IS NULL OR fields_present=1),
    legacy_questions_present INTEGER CHECK(legacy_questions_present IS NULL OR legacy_questions_present=1),
    state_present INTEGER CHECK(state_present IS NULL OR state_present=1),
    state_status TEXT CHECK(state_status IN ('pending','answered','cancelled')),
    state_message TEXT,
    state_answer_present INTEGER CHECK(state_answer_present IS NULL OR state_answer_present=1),
    metadata_present INTEGER CHECK(metadata_present IS NULL OR metadata_present=1),
    metadata_kind TEXT,
    metadata_tool_present INTEGER CHECK(metadata_tool_present IS NULL OR metadata_tool_present=1),
    metadata_tool_id TEXT,
    metadata_tool_message_id TEXT,
    factory_handoff_present INTEGER CHECK(factory_handoff_present IS NULL OR factory_handoff_present=1),
    handoff_requested_intent_id TEXT,
    direct_intent_present INTEGER CHECK(direct_intent_present IS NULL OR direct_intent_present=1),
    direct_intent_title TEXT,
    direct_intent_prompt TEXT,
    direct_intent_enqueue INTEGER CHECK(direct_intent_enqueue IS NULL OR direct_intent_enqueue IN (0,1)),
    permission_action TEXT,
    resources_present INTEGER CHECK(resources_present IS NULL OR resources_present=1),
    save_present INTEGER CHECK(save_present IS NULL OR save_present=1),
    source_present INTEGER CHECK(source_present IS NULL OR source_present=1),
    source_type TEXT,
    source_id TEXT,
    source_message_id TEXT,
    message TEXT,
    clarification_ticket_id TEXT,
    clarification_source_command TEXT,
    clarification_stage TEXT,
    UNIQUE(command_id,origin,origin_position),
    CHECK((source_present IS NULL)=(source_type IS NULL)),
    CHECK((source_present IS NULL)=(source_id IS NULL)),
    CHECK((source_present IS NULL)=(source_message_id IS NULL)),
    CHECK(source_type IS NULL OR source_type='tool'),
    CHECK((direct_intent_present IS NULL)=(direct_intent_title IS NULL)),
    CHECK((direct_intent_present IS NULL)=(direct_intent_prompt IS NULL)),
    CHECK((direct_intent_present IS NULL)=(direct_intent_enqueue IS NULL)),
    CHECK(metadata_present IS NOT NULL OR (direct_intent_present IS NULL AND factory_handoff_present IS NULL)),
    CHECK(metadata_present IS NOT NULL OR (metadata_kind IS NULL AND metadata_tool_present IS NULL)),
    CHECK((metadata_tool_present IS NULL)=(metadata_tool_id IS NULL)),
    CHECK((metadata_tool_present IS NULL)=(metadata_tool_message_id IS NULL)),
    CHECK((state_present IS NULL)=(state_status IS NULL)),
    CHECK((state_answer_present IS NOT NULL)=COALESCE(state_status='answered',0)),
    CHECK(state_message IS NULL OR COALESCE(state_status='cancelled',0)),
    CHECK(handoff_requested_intent_id IS NULL OR factory_handoff_present IS NOT NULL)
);
CREATE INDEX question_payloads_command ON question_payloads(command_id);

CREATE TABLE question_form_fields (
    payload_id INTEGER NOT NULL REFERENCES question_payloads(payload_id) ON DELETE CASCADE,
    field_position INTEGER NOT NULL CHECK(field_position>=0),
    field_key TEXT NOT NULL,
    field_type TEXT NOT NULL,
    title TEXT,
    description TEXT,
    required INTEGER CHECK(required IS NULL OR required IN (0,1)),
    hidden INTEGER CHECK(hidden IS NULL OR hidden IN (0,1)),
    conditions_present INTEGER CHECK(conditions_present IS NULL OR conditions_present=1),
    string_format TEXT,
    min_length TEXT CHECK(min_length IS NULL OR (
        length(min_length) BETWEEN 1 AND 20 AND min_length NOT GLOB '*[^0-9]*'
        AND (min_length='0' OR substr(min_length,1,1)<>'0')
        AND (length(min_length)<20 OR min_length<='18446744073709551615'))),
    max_length TEXT CHECK(max_length IS NULL OR (
        length(max_length) BETWEEN 1 AND 20 AND max_length NOT GLOB '*[^0-9]*'
        AND (max_length='0' OR substr(max_length,1,1)<>'0')
        AND (length(max_length)<20 OR max_length<='18446744073709551615'))),
    pattern TEXT,
    placeholder TEXT,
    default_value_kind TEXT CHECK(default_value_kind IN ('text','boolean','signed','unsigned','real','selections')),
    default_value_text TEXT,
    default_value_boolean INTEGER CHECK(default_value_boolean IS NULL OR default_value_boolean IN (0,1)),
    default_value_signed INTEGER,
    default_value_unsigned TEXT CHECK(default_value_unsigned IS NULL OR (
        length(default_value_unsigned) BETWEEN 1 AND 20 AND default_value_unsigned NOT GLOB '*[^0-9]*'
        AND (default_value_unsigned='0' OR substr(default_value_unsigned,1,1)<>'0')
        AND (length(default_value_unsigned)<20 OR default_value_unsigned<='18446744073709551615'))),
    default_value_real REAL,
    default_value_negative_zero INTEGER NOT NULL DEFAULT 0 CHECK(default_value_negative_zero IN (0,1)
        AND (default_value_negative_zero=0 OR COALESCE(default_value_kind='real' AND default_value_real=0,0))),
    options_present INTEGER CHECK(options_present IS NULL OR options_present=1),
    custom INTEGER CHECK(custom IS NULL OR custom IN (0,1)),
    minimum_kind TEXT CHECK(minimum_kind IN ('text','boolean','signed','unsigned','real','selections')),
    minimum_text TEXT,
    minimum_boolean INTEGER CHECK(minimum_boolean IS NULL OR minimum_boolean IN (0,1)),
    minimum_signed INTEGER,
    minimum_unsigned TEXT CHECK(minimum_unsigned IS NULL OR (
        length(minimum_unsigned) BETWEEN 1 AND 20 AND minimum_unsigned NOT GLOB '*[^0-9]*'
        AND (minimum_unsigned='0' OR substr(minimum_unsigned,1,1)<>'0')
        AND (length(minimum_unsigned)<20 OR minimum_unsigned<='18446744073709551615'))),
    minimum_real REAL,
    minimum_negative_zero INTEGER NOT NULL DEFAULT 0 CHECK(minimum_negative_zero IN (0,1)
        AND (minimum_negative_zero=0 OR COALESCE(minimum_kind='real' AND minimum_real=0,0))),
    maximum_kind TEXT CHECK(maximum_kind IN ('text','boolean','signed','unsigned','real','selections')),
    maximum_text TEXT,
    maximum_boolean INTEGER CHECK(maximum_boolean IS NULL OR maximum_boolean IN (0,1)),
    maximum_signed INTEGER,
    maximum_unsigned TEXT CHECK(maximum_unsigned IS NULL OR (
        length(maximum_unsigned) BETWEEN 1 AND 20 AND maximum_unsigned NOT GLOB '*[^0-9]*'
        AND (maximum_unsigned='0' OR substr(maximum_unsigned,1,1)<>'0')
        AND (length(maximum_unsigned)<20 OR maximum_unsigned<='18446744073709551615'))),
    maximum_real REAL,
    maximum_negative_zero INTEGER NOT NULL DEFAULT 0 CHECK(maximum_negative_zero IN (0,1)
        AND (maximum_negative_zero=0 OR COALESCE(maximum_kind='real' AND maximum_real=0,0))),
    min_items TEXT CHECK(min_items IS NULL OR (
        length(min_items) BETWEEN 1 AND 20 AND min_items NOT GLOB '*[^0-9]*'
        AND (min_items='0' OR substr(min_items,1,1)<>'0')
        AND (length(min_items)<20 OR min_items<='18446744073709551615'))),
    max_items TEXT CHECK(max_items IS NULL OR (
        length(max_items) BETWEEN 1 AND 20 AND max_items NOT GLOB '*[^0-9]*'
        AND (max_items='0' OR substr(max_items,1,1)<>'0')
        AND (length(max_items)<20 OR max_items<='18446744073709551615'))),
    url TEXT,
    PRIMARY KEY(payload_id,field_position),
    CHECK(field_type IN ('string','number','integer','boolean','multiselect','external')),
    CHECK(
        (default_value_kind='text' AND default_value_text IS NOT NULL AND default_value_boolean IS NULL AND default_value_signed IS NULL AND default_value_unsigned IS NULL AND default_value_real IS NULL)
        OR (default_value_kind='boolean' AND default_value_text IS NULL AND default_value_boolean IS NOT NULL AND default_value_signed IS NULL AND default_value_unsigned IS NULL AND default_value_real IS NULL)
        OR (default_value_kind='signed' AND default_value_text IS NULL AND default_value_boolean IS NULL AND default_value_signed IS NOT NULL AND default_value_unsigned IS NULL AND default_value_real IS NULL)
        OR (default_value_kind='unsigned' AND default_value_text IS NULL AND default_value_boolean IS NULL AND default_value_signed IS NULL AND default_value_unsigned IS NOT NULL AND default_value_real IS NULL)
        OR (default_value_kind='real' AND default_value_text IS NULL AND default_value_boolean IS NULL AND default_value_signed IS NULL AND default_value_unsigned IS NULL AND default_value_real IS NOT NULL)
        OR (default_value_kind='selections' AND default_value_text IS NULL AND default_value_boolean IS NULL AND default_value_signed IS NULL AND default_value_unsigned IS NULL AND default_value_real IS NULL)
        OR (default_value_kind IS NULL AND default_value_text IS NULL AND default_value_boolean IS NULL AND default_value_signed IS NULL AND default_value_unsigned IS NULL AND default_value_real IS NULL)),
    CHECK(
        (minimum_kind='text' AND minimum_text IS NOT NULL AND minimum_boolean IS NULL AND minimum_signed IS NULL AND minimum_unsigned IS NULL AND minimum_real IS NULL)
        OR (minimum_kind='boolean' AND minimum_text IS NULL AND minimum_boolean IS NOT NULL AND minimum_signed IS NULL AND minimum_unsigned IS NULL AND minimum_real IS NULL)
        OR (minimum_kind='signed' AND minimum_text IS NULL AND minimum_boolean IS NULL AND minimum_signed IS NOT NULL AND minimum_unsigned IS NULL AND minimum_real IS NULL)
        OR (minimum_kind='unsigned' AND minimum_text IS NULL AND minimum_boolean IS NULL AND minimum_signed IS NULL AND minimum_unsigned IS NOT NULL AND minimum_real IS NULL)
        OR (minimum_kind='real' AND minimum_text IS NULL AND minimum_boolean IS NULL AND minimum_signed IS NULL AND minimum_unsigned IS NULL AND minimum_real IS NOT NULL)
        OR (minimum_kind='selections' AND minimum_text IS NULL AND minimum_boolean IS NULL AND minimum_signed IS NULL AND minimum_unsigned IS NULL AND minimum_real IS NULL)
        OR (minimum_kind IS NULL AND minimum_text IS NULL AND minimum_boolean IS NULL AND minimum_signed IS NULL AND minimum_unsigned IS NULL AND minimum_real IS NULL)),
    CHECK(
        (maximum_kind='text' AND maximum_text IS NOT NULL AND maximum_boolean IS NULL AND maximum_signed IS NULL AND maximum_unsigned IS NULL AND maximum_real IS NULL)
        OR (maximum_kind='boolean' AND maximum_text IS NULL AND maximum_boolean IS NOT NULL AND maximum_signed IS NULL AND maximum_unsigned IS NULL AND maximum_real IS NULL)
        OR (maximum_kind='signed' AND maximum_text IS NULL AND maximum_boolean IS NULL AND maximum_signed IS NOT NULL AND maximum_unsigned IS NULL AND maximum_real IS NULL)
        OR (maximum_kind='unsigned' AND maximum_text IS NULL AND maximum_boolean IS NULL AND maximum_signed IS NULL AND maximum_unsigned IS NOT NULL AND maximum_real IS NULL)
        OR (maximum_kind='real' AND maximum_text IS NULL AND maximum_boolean IS NULL AND maximum_signed IS NULL AND maximum_unsigned IS NULL AND maximum_real IS NOT NULL)
        OR (maximum_kind='selections' AND maximum_text IS NULL AND maximum_boolean IS NULL AND maximum_signed IS NULL AND maximum_unsigned IS NULL AND maximum_real IS NULL)
        OR (maximum_kind IS NULL AND maximum_text IS NULL AND maximum_boolean IS NULL AND maximum_signed IS NULL AND maximum_unsigned IS NULL AND maximum_real IS NULL))
);

CREATE TABLE question_form_options (
    payload_id INTEGER NOT NULL,
    field_position INTEGER NOT NULL CHECK(field_position>=0),
    option_position INTEGER NOT NULL CHECK(option_position>=0),
    option_value TEXT NOT NULL,
    label TEXT,
    description TEXT,
    PRIMARY KEY(payload_id,field_position,option_position),
    FOREIGN KEY(payload_id,field_position) REFERENCES question_form_fields(payload_id,field_position) ON DELETE CASCADE
);

CREATE TABLE question_form_conditions (
    payload_id INTEGER NOT NULL,
    field_position INTEGER NOT NULL CHECK(field_position>=0),
    condition_position INTEGER NOT NULL CHECK(condition_position>=0),
    dependency_key TEXT NOT NULL,
    comparison TEXT NOT NULL,
    expected_value_kind TEXT NOT NULL CHECK(expected_value_kind IN ('text','boolean','signed','unsigned','real','selections')),
    expected_value_text TEXT,
    expected_value_boolean INTEGER CHECK(expected_value_boolean IS NULL OR expected_value_boolean IN (0,1)),
    expected_value_signed INTEGER,
    expected_value_unsigned TEXT CHECK(expected_value_unsigned IS NULL OR (
        length(expected_value_unsigned) BETWEEN 1 AND 20 AND expected_value_unsigned NOT GLOB '*[^0-9]*'
        AND (expected_value_unsigned='0' OR substr(expected_value_unsigned,1,1)<>'0')
        AND (length(expected_value_unsigned)<20 OR expected_value_unsigned<='18446744073709551615'))),
    expected_value_real REAL,
    expected_value_negative_zero INTEGER NOT NULL DEFAULT 0 CHECK(expected_value_negative_zero IN (0,1)
        AND (expected_value_negative_zero=0 OR COALESCE(expected_value_kind='real' AND expected_value_real=0,0))),
    PRIMARY KEY(payload_id,field_position,condition_position),
    FOREIGN KEY(payload_id,field_position) REFERENCES question_form_fields(payload_id,field_position) ON DELETE CASCADE,
    CHECK(comparison IN ('eq','neq')),
    CHECK(expected_value_kind<>'selections'),
    CHECK(
        (expected_value_kind='text' AND expected_value_text IS NOT NULL AND expected_value_boolean IS NULL AND expected_value_signed IS NULL AND expected_value_unsigned IS NULL AND expected_value_real IS NULL)
        OR (expected_value_kind='boolean' AND expected_value_text IS NULL AND expected_value_boolean IS NOT NULL AND expected_value_signed IS NULL AND expected_value_unsigned IS NULL AND expected_value_real IS NULL)
        OR (expected_value_kind='signed' AND expected_value_text IS NULL AND expected_value_boolean IS NULL AND expected_value_signed IS NOT NULL AND expected_value_unsigned IS NULL AND expected_value_real IS NULL)
        OR (expected_value_kind='unsigned' AND expected_value_text IS NULL AND expected_value_boolean IS NULL AND expected_value_signed IS NULL AND expected_value_unsigned IS NOT NULL AND expected_value_real IS NULL)
        OR (expected_value_kind='real' AND expected_value_text IS NULL AND expected_value_boolean IS NULL AND expected_value_signed IS NULL AND expected_value_unsigned IS NULL AND expected_value_real IS NOT NULL))
);

CREATE TABLE question_form_default_selections (
    payload_id INTEGER NOT NULL,
    field_position INTEGER NOT NULL CHECK(field_position>=0),
    selection_position INTEGER NOT NULL CHECK(selection_position>=0),
    selection TEXT NOT NULL,
    PRIMARY KEY(payload_id,field_position,selection_position),
    FOREIGN KEY(payload_id,field_position) REFERENCES question_form_fields(payload_id,field_position) ON DELETE CASCADE
);

CREATE TABLE question_legacy_items (
    payload_id INTEGER NOT NULL REFERENCES question_payloads(payload_id) ON DELETE CASCADE,
    question_position INTEGER NOT NULL CHECK(question_position>=0),
    header TEXT,
    question_text TEXT,
    multiple INTEGER CHECK(multiple IS NULL OR multiple IN (0,1)),
    custom INTEGER CHECK(custom IS NULL OR custom IN (0,1)),
    options_present INTEGER CHECK(options_present IS NULL OR options_present=1),
    PRIMARY KEY(payload_id,question_position)
);

CREATE TABLE question_legacy_options (
    payload_id INTEGER NOT NULL,
    question_position INTEGER NOT NULL CHECK(question_position>=0),
    option_position INTEGER NOT NULL CHECK(option_position>=0),
    label TEXT NOT NULL,
    description TEXT,
    PRIMARY KEY(payload_id,question_position,option_position),
    FOREIGN KEY(payload_id,question_position) REFERENCES question_legacy_items(payload_id,question_position) ON DELETE CASCADE
);

CREATE TABLE question_permission_resources (
    payload_id INTEGER NOT NULL REFERENCES question_payloads(payload_id) ON DELETE CASCADE,
    resource_position INTEGER NOT NULL CHECK(resource_position>=0),
    resource TEXT NOT NULL,
    PRIMARY KEY(payload_id,resource_position)
);

CREATE TABLE question_permission_save_patterns (
    payload_id INTEGER NOT NULL REFERENCES question_payloads(payload_id) ON DELETE CASCADE,
    pattern_position INTEGER NOT NULL CHECK(pattern_position>=0),
    pattern TEXT NOT NULL,
    PRIMARY KEY(payload_id,pattern_position)
);

CREATE TABLE question_native_answers (
    payload_id INTEGER NOT NULL REFERENCES question_payloads(payload_id) ON DELETE CASCADE,
    field_key TEXT NOT NULL,
    answer_value_kind TEXT NOT NULL CHECK(answer_value_kind IN ('text','boolean','signed','unsigned','real','selections')),
    answer_value_text TEXT,
    answer_value_boolean INTEGER CHECK(answer_value_boolean IS NULL OR answer_value_boolean IN (0,1)),
    answer_value_signed INTEGER,
    answer_value_unsigned TEXT CHECK(answer_value_unsigned IS NULL OR (
        length(answer_value_unsigned) BETWEEN 1 AND 20 AND answer_value_unsigned NOT GLOB '*[^0-9]*'
        AND (answer_value_unsigned='0' OR substr(answer_value_unsigned,1,1)<>'0')
        AND (length(answer_value_unsigned)<20 OR answer_value_unsigned<='18446744073709551615'))),
    answer_value_real REAL,
    answer_value_negative_zero INTEGER NOT NULL DEFAULT 0 CHECK(answer_value_negative_zero IN (0,1)
        AND (answer_value_negative_zero=0 OR COALESCE(answer_value_kind='real' AND answer_value_real=0,0))),
    PRIMARY KEY(payload_id,field_key),
    CHECK(
        (answer_value_kind='text' AND answer_value_text IS NOT NULL AND answer_value_boolean IS NULL AND answer_value_signed IS NULL AND answer_value_unsigned IS NULL AND answer_value_real IS NULL)
        OR (answer_value_kind='boolean' AND answer_value_text IS NULL AND answer_value_boolean IS NOT NULL AND answer_value_signed IS NULL AND answer_value_unsigned IS NULL AND answer_value_real IS NULL)
        OR (answer_value_kind='signed' AND answer_value_text IS NULL AND answer_value_boolean IS NULL AND answer_value_signed IS NOT NULL AND answer_value_unsigned IS NULL AND answer_value_real IS NULL)
        OR (answer_value_kind='unsigned' AND answer_value_text IS NULL AND answer_value_boolean IS NULL AND answer_value_signed IS NULL AND answer_value_unsigned IS NOT NULL AND answer_value_real IS NULL)
        OR (answer_value_kind='real' AND answer_value_text IS NULL AND answer_value_boolean IS NULL AND answer_value_signed IS NULL AND answer_value_unsigned IS NULL AND answer_value_real IS NOT NULL)
        OR (answer_value_kind='selections' AND answer_value_text IS NULL AND answer_value_boolean IS NULL AND answer_value_signed IS NULL AND answer_value_unsigned IS NULL AND answer_value_real IS NULL))
);

CREATE TABLE question_native_answer_selections (
    payload_id INTEGER NOT NULL,
    field_key TEXT NOT NULL,
    selection_position INTEGER NOT NULL CHECK(selection_position>=0),
    selection TEXT NOT NULL,
    PRIMARY KEY(payload_id,field_key,selection_position),
    FOREIGN KEY(payload_id,field_key) REFERENCES question_native_answers(payload_id,field_key) ON DELETE CASCADE
);

CREATE TABLE question_snapshots (
    command_id TEXT PRIMARY KEY NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    session_id TEXT NOT NULL
);

CREATE TABLE question_snapshot_items (
    command_id TEXT NOT NULL REFERENCES question_snapshots(command_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position>=0),
    external_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('form','permission')),
    payload_id INTEGER NOT NULL UNIQUE REFERENCES question_payloads(payload_id) ON DELETE CASCADE,
    PRIMARY KEY(command_id,position)
);

CREATE TABLE question_replies (
    command_id TEXT NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    request_id TEXT NOT NULL,
    payload_id INTEGER NOT NULL UNIQUE REFERENCES question_payloads(payload_id) ON DELETE CASCADE,
    delivery_request TEXT NOT NULL,
    state TEXT CHECK(state IN ('pending','answer_queued','answered','unknown','rejected')),
    reported INTEGER NOT NULL CHECK(reported IN (0,1)),
    answered_at_ms TEXT CHECK(answered_at_ms IS NULL OR (
        length(answered_at_ms) BETWEEN 1 AND 20 AND answered_at_ms NOT GLOB '*[^0-9]*'
        AND (answered_at_ms='0' OR substr(answered_at_ms,1,1)<>'0')
        AND (length(answered_at_ms)<20 OR answered_at_ms<='18446744073709551615'))),
    reply_started_at_ms TEXT CHECK(reply_started_at_ms IS NULL OR (
        length(reply_started_at_ms) BETWEEN 1 AND 20 AND reply_started_at_ms NOT GLOB '*[^0-9]*'
        AND (reply_started_at_ms='0' OR substr(reply_started_at_ms,1,1)<>'0')
        AND (length(reply_started_at_ms)<20 OR reply_started_at_ms<='18446744073709551615'))),
    continuation_prompt TEXT,
    question_id TEXT NOT NULL,
    question_command_id TEXT NOT NULL,
    session_id TEXT NOT NULL,
    orchestration_note TEXT NOT NULL,
    revision TEXT NOT NULL CHECK(
        length(revision) BETWEEN 1 AND 20 AND revision NOT GLOB '*[^0-9]*'
        AND (revision='0' OR substr(revision,1,1)<>'0')
        AND (length(revision)<20 OR revision<='18446744073709551615')),
    question_state TEXT NOT NULL CHECK(question_state IN ('pending','answer_queued','answered','unknown','rejected')),
    answer_present INTEGER NOT NULL CHECK(answer_present IN (0,1)),
    answer_request TEXT,
    external_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('form','permission')),
    PRIMARY KEY(command_id,request_id)
);

CREATE TABLE question_reply_answer_values (
    command_id TEXT NOT NULL,
    request_id TEXT NOT NULL,
    field_key TEXT NOT NULL,
    answer_value_kind TEXT NOT NULL CHECK(answer_value_kind IN ('text','boolean','signed','unsigned','real','selections')),
    answer_value_text TEXT,
    answer_value_boolean INTEGER CHECK(answer_value_boolean IS NULL OR answer_value_boolean IN (0,1)),
    answer_value_signed INTEGER,
    answer_value_unsigned TEXT CHECK(answer_value_unsigned IS NULL OR (
        length(answer_value_unsigned) BETWEEN 1 AND 20 AND answer_value_unsigned NOT GLOB '*[^0-9]*'
        AND (answer_value_unsigned='0' OR substr(answer_value_unsigned,1,1)<>'0')
        AND (length(answer_value_unsigned)<20 OR answer_value_unsigned<='18446744073709551615'))),
    answer_value_real REAL,
    answer_value_negative_zero INTEGER NOT NULL DEFAULT 0 CHECK(answer_value_negative_zero IN (0,1)
        AND (answer_value_negative_zero=0 OR COALESCE(answer_value_kind='real' AND answer_value_real=0,0))),
    PRIMARY KEY(command_id,request_id,field_key),
    FOREIGN KEY(command_id,request_id) REFERENCES question_replies(command_id,request_id) ON DELETE CASCADE,
    CHECK(
        (answer_value_kind='text' AND answer_value_text IS NOT NULL AND answer_value_boolean IS NULL AND answer_value_signed IS NULL AND answer_value_unsigned IS NULL AND answer_value_real IS NULL)
        OR (answer_value_kind='boolean' AND answer_value_text IS NULL AND answer_value_boolean IS NOT NULL AND answer_value_signed IS NULL AND answer_value_unsigned IS NULL AND answer_value_real IS NULL)
        OR (answer_value_kind='signed' AND answer_value_text IS NULL AND answer_value_boolean IS NULL AND answer_value_signed IS NOT NULL AND answer_value_unsigned IS NULL AND answer_value_real IS NULL)
        OR (answer_value_kind='unsigned' AND answer_value_text IS NULL AND answer_value_boolean IS NULL AND answer_value_signed IS NULL AND answer_value_unsigned IS NOT NULL AND answer_value_real IS NULL)
        OR (answer_value_kind='real' AND answer_value_text IS NULL AND answer_value_boolean IS NULL AND answer_value_signed IS NULL AND answer_value_unsigned IS NULL AND answer_value_real IS NOT NULL)
        OR (answer_value_kind='selections' AND answer_value_text IS NULL AND answer_value_boolean IS NULL AND answer_value_signed IS NULL AND answer_value_unsigned IS NULL AND answer_value_real IS NULL))
);

CREATE TABLE question_reply_answer_selections (
    command_id TEXT NOT NULL,
    request_id TEXT NOT NULL,
    field_key TEXT NOT NULL,
    selection_position INTEGER NOT NULL CHECK(selection_position>=0),
    selection TEXT NOT NULL,
    PRIMARY KEY(command_id,request_id,field_key,selection_position),
    FOREIGN KEY(command_id,request_id,field_key)
        REFERENCES question_reply_answer_values(command_id,request_id,field_key) ON DELETE CASCADE
);
