-- Exact native scalar identifiers may contain NUL; PostgreSQL text cannot.
-- These are UTF-8 scalar bytes, never serialized objects or message payloads.
ALTER TABLE archive_messages
    ALTER COLUMN provider_id TYPE bytea USING convert_to(provider_id,'UTF8'),
    ALTER COLUMN model_id TYPE bytea USING convert_to(model_id,'UTF8');
