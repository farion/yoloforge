-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_release_attributes (
    version_id bigint NOT NULL,
    ordinal_0 bigint NOT NULL CHECK(ordinal_0>=0),
    member_key bytea NOT NULL,
    PRIMARY KEY(version_id,ordinal_0),
    FOREIGN KEY(version_id) REFERENCES history_release(version_id) ON DELETE CASCADE,
    UNIQUE(version_id,member_key),
    record_root_present boolean,
    record_root_text bytea,
    record_root_boolean boolean,
    record_root_signed bigint,
    record_root_unsigned numeric(20,0),
    record_root_real double precision,
    record_root_selections boolean,
    CHECK(num_nonnulls(record_root_text,record_root_boolean,record_root_signed,record_root_unsigned,record_root_real,record_root_selections)=CASE WHEN record_root_present IS TRUE THEN 1 ELSE 0 END),
    CHECK(record_root_unsigned BETWEEN 0 AND 18446744073709551615),
    CHECK(record_root_selections IS NULL OR record_root_selections),
    CHECK(record_root_selections IS NULL)
);
