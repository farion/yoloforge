-- Native tool output can contain JSON-escaped NULs (e.g. UTF-16 output read as
-- UTF-8 on Windows). Keep archive_messages.data unchanged. Replace actual JSON
-- NUL escapes only in the temporary input to the usage projection. Match even
-- backslash pairs so a literal "\\u0000" is not mistaken for a NUL escape.

CREATE OR REPLACE FUNCTION factory_update_archive_usage() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO archive_message_usage(sequence,data)
        VALUES(NEW.sequence,factory_archive_usage(
            regexp_replace(NEW.data, '(?<!\\)((?:\\\\)*)\\u0000', '\1\\ufffd', 'g')::jsonb))
        ON CONFLICT(sequence) DO UPDATE SET data=excluded.data;
    RETURN NEW;
END
$$;

UPDATE factory_schema SET version=69;
