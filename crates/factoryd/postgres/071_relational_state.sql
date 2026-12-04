-- Decode legacy records once, preserving all known fields. Unknown shapes
-- abort the surrounding migration transaction instead of silently losing data.
DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM session_closures
        WHERE jsonb_typeof(data::jsonb) IS DISTINCT FROM 'object'
            OR (data::jsonb - ARRAY['request_id','root_command_id','last_command_id',
                'session_id','reason','closed_unix_ms']) <> '{}'::jsonb
            OR NOT (data::jsonb ?& ARRAY['request_id','root_command_id','last_command_id',
                'session_id','reason','closed_unix_ms'])
            OR data::jsonb->>'root_command_id' IS DISTINCT FROM root_command_id
            OR jsonb_typeof(data::jsonb->'request_id') IS DISTINCT FROM 'string'
            OR jsonb_typeof(data::jsonb->'last_command_id') IS DISTINCT FROM 'string'
            OR jsonb_typeof(data::jsonb->'session_id') IS DISTINCT FROM 'string'
            OR jsonb_typeof(data::jsonb->'reason') IS DISTINCT FROM 'string'
            OR jsonb_typeof(data::jsonb->'closed_unix_ms') IS DISTINCT FROM 'number'
    ) THEN
        RAISE EXCEPTION 'Session closure migration blocked: unsupported legacy record; preserve and model its fields first';
    END IF;
END
$$;

ALTER TABLE session_closures
    ADD COLUMN request_id text COLLATE "C",
    ADD COLUMN last_command_id text COLLATE "C",
    ADD COLUMN session_id text,
    ADD COLUMN reason text,
    ADD COLUMN closed_unix_ms bigint;

UPDATE session_closures SET
    request_id=data::jsonb->>'request_id',
    last_command_id=data::jsonb->>'last_command_id',
    session_id=data::jsonb->>'session_id',
    reason=data::jsonb->>'reason',
    closed_unix_ms=(data::jsonb->>'closed_unix_ms')::bigint;

-- Round-trip verification happens before removing the source. It also rejects
-- fractional timestamps and any other conversion that changes a stored value.
DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM session_closures
        WHERE data::jsonb IS DISTINCT FROM jsonb_build_object(
            'root_command_id',root_command_id,'request_id',request_id,
            'last_command_id',last_command_id,'session_id',session_id,
            'reason',reason,'closed_unix_ms',closed_unix_ms)
    ) THEN
        RAISE EXCEPTION 'Session closure migration blocked: relational round-trip differs from original';
    END IF;
END
$$;

ALTER TABLE session_closures
    ALTER COLUMN request_id SET NOT NULL,
    ALTER COLUMN last_command_id SET NOT NULL,
    ALTER COLUMN session_id SET NOT NULL,
    ALTER COLUMN reason SET NOT NULL,
    ALTER COLUMN closed_unix_ms SET NOT NULL,
    ADD CONSTRAINT session_closures_timestamp CHECK(closed_unix_ms>=0),
    DROP COLUMN data;

DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM input_purges WHERE cleanup_cursor IS NOT NULL AND (
            jsonb_typeof(cleanup_cursor::jsonb) IS DISTINCT FROM 'object'
            OR (cleanup_cursor::jsonb - ARRAY['phase','item','after']) <> '{}'::jsonb
            OR NOT (cleanup_cursor::jsonb ?& ARRAY['phase','item','after'])
            OR jsonb_typeof(cleanup_cursor::jsonb->'phase') IS DISTINCT FROM 'number'
            OR jsonb_typeof(cleanup_cursor::jsonb->'item') IS DISTINCT FROM 'number'
            OR jsonb_typeof(cleanup_cursor::jsonb->'after') IS DISTINCT FROM 'number')
    ) THEN
        RAISE EXCEPTION 'Cleanup cursor migration blocked: unsupported legacy record';
    END IF;
END
$$;

ALTER TABLE input_purges
    ADD COLUMN cleanup_phase integer NOT NULL DEFAULT 0 CHECK(cleanup_phase>=0),
    ADD COLUMN cleanup_item bigint NOT NULL DEFAULT 0 CHECK(cleanup_item>=0),
    ADD COLUMN cleanup_after bigint NOT NULL DEFAULT 0 CHECK(cleanup_after>=0);

UPDATE input_purges SET
    cleanup_phase=(cleanup_cursor::jsonb->>'phase')::integer,
    cleanup_item=(cleanup_cursor::jsonb->>'item')::bigint,
    cleanup_after=(cleanup_cursor::jsonb->>'after')::bigint
    WHERE cleanup_cursor IS NOT NULL;

DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM input_purges WHERE cleanup_cursor IS NOT NULL
            AND cleanup_cursor::jsonb IS DISTINCT FROM jsonb_build_object(
                'phase',cleanup_phase,'item',cleanup_item,'after',cleanup_after)
    ) THEN
        RAISE EXCEPTION 'Cleanup cursor migration blocked: relational round-trip differs from original';
    END IF;
END
$$;
ALTER TABLE input_purges DROP COLUMN cleanup_cursor;
