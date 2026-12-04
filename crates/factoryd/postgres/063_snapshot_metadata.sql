CREATE INDEX IF NOT EXISTS events_failed_command_activity
    ON events(aggregate_id,created_unix_ms)
    WHERE kind='command.updated' AND (payload::jsonb #>> ARRAY['state'])='failed';

-- Retain original archive JSON byte-for-byte; project only the fields used by
-- usage calculations. PostgreSQL parses large native message bodies on writes,
-- rather than repeatedly while serving every desktop snapshot.
CREATE FUNCTION factory_archive_usage(document jsonb) RETURNS jsonb
LANGUAGE plpgsql IMMUTABLE STRICT PARALLEL SAFE AS $$
BEGIN
    RETURN jsonb_build_object(
        'type', document->'type',
        'time', jsonb_build_object(
            'created', document #> ARRAY['time','created'],
            'completed', document #> ARRAY['time','completed']),
        'tokens', document->'tokens',
        'model', jsonb_build_object(
            'providerID', document #> ARRAY['model','providerID'],
            'id', document #> ARRAY['model','id']),
        'cost', document->'cost');
END
$$;

CREATE TABLE archive_message_usage (
    sequence BIGINT PRIMARY KEY REFERENCES archive_messages(sequence)
        ON DELETE CASCADE ON UPDATE CASCADE,
    data JSONB NOT NULL
);

CREATE FUNCTION factory_update_archive_usage() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO archive_message_usage(sequence,data)
        VALUES(NEW.sequence,factory_archive_usage(
            regexp_replace(NEW.data, '(?<!\\)((?:\\\\)*)\\u0000', '\1\\ufffd', 'g')::jsonb))
        ON CONFLICT(sequence) DO UPDATE SET data=excluded.data;
    RETURN NEW;
END
$$;

CREATE TRIGGER archive_message_usage_update
    AFTER INSERT OR UPDATE ON archive_messages
    FOR EACH ROW EXECUTE FUNCTION factory_update_archive_usage();

INSERT INTO archive_message_usage(sequence,data)
    SELECT sequence,factory_archive_usage(
        regexp_replace(data, '(?<!\\)((?:\\\\)*)\\u0000', '\1\\ufffd', 'g')::jsonb) FROM archive_messages;
ANALYZE archive_message_usage;
UPDATE factory_schema SET version=63;
