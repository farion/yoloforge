-- Typed field answers. There is deliberately no object/array node encoding.
ALTER TABLE questions ADD COLUMN IF NOT EXISTS answer_present boolean NOT NULL DEFAULT false;
CREATE TABLE IF NOT EXISTS question_answer_values (
    question_id text COLLATE "C" NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
    field_key_utf8 bytea NOT NULL,
    kind text NOT NULL CHECK(kind IN ('text','boolean','signed','unsigned','real','selections')),
    text_utf8 bytea,
    boolean_value boolean,
    signed_value bigint,
    unsigned_value numeric(20,0) CHECK(unsigned_value BETWEEN 0 AND 18446744073709551615),
    real_value double precision,
    PRIMARY KEY(question_id,field_key_utf8),
    CHECK(
        (kind='text' AND text_utf8 IS NOT NULL AND boolean_value IS NULL AND signed_value IS NULL AND unsigned_value IS NULL AND real_value IS NULL)
        OR (kind='boolean' AND text_utf8 IS NULL AND boolean_value IS NOT NULL AND signed_value IS NULL AND unsigned_value IS NULL AND real_value IS NULL)
        OR (kind='signed' AND text_utf8 IS NULL AND boolean_value IS NULL AND signed_value IS NOT NULL AND unsigned_value IS NULL AND real_value IS NULL)
        OR (kind='unsigned' AND text_utf8 IS NULL AND boolean_value IS NULL AND signed_value IS NULL AND unsigned_value IS NOT NULL AND real_value IS NULL)
        OR (kind='real' AND text_utf8 IS NULL AND boolean_value IS NULL AND signed_value IS NULL AND unsigned_value IS NULL AND real_value IS NOT NULL)
        OR (kind='selections' AND text_utf8 IS NULL AND boolean_value IS NULL AND signed_value IS NULL AND unsigned_value IS NULL AND real_value IS NULL)
    )
);
CREATE TABLE IF NOT EXISTS question_answer_selections (
    question_id text COLLATE "C" NOT NULL,
    field_key_utf8 bytea NOT NULL,
    position integer NOT NULL CHECK(position>=0),
    selection_utf8 bytea NOT NULL,
    PRIMARY KEY(question_id,field_key_utf8,position),
    FOREIGN KEY(question_id,field_key_utf8) REFERENCES question_answer_values(question_id,field_key_utf8) ON DELETE CASCADE
);
