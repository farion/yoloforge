-- Immutable runner-observed identities. Existing command FK and row identities
-- stay in place; only the serialized representation is replaced.
DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM runtime_bindings
        WHERE jsonb_typeof(data::jsonb) IS DISTINCT FROM 'object'
            OR (data::jsonb - ARRAY['command_id','stream_id','runner_id','ownership_epoch',
                'runtime','daemon_id','endpoint','workspace']) <> '{}'::jsonb
            OR NOT (data::jsonb ?& ARRAY['command_id','stream_id','runner_id','ownership_epoch',
                'runtime','daemon_id','endpoint','workspace'])
            OR data::jsonb->>'command_id' IS DISTINCT FROM command_id
            OR jsonb_typeof(data::jsonb->'stream_id') IS DISTINCT FROM 'string'
            OR jsonb_typeof(data::jsonb->'runner_id') IS DISTINCT FROM 'string'
            OR jsonb_typeof(data::jsonb->'ownership_epoch') IS DISTINCT FROM 'number'
            OR jsonb_typeof(data::jsonb->'daemon_id') IS DISTINCT FROM 'string'
            OR jsonb_typeof(data::jsonb->'endpoint') IS DISTINCT FROM 'string'
            OR jsonb_typeof(data::jsonb->'workspace') IS DISTINCT FROM 'string'
            OR jsonb_typeof(data::jsonb->'runtime') IS DISTINCT FROM 'object'
            OR ((data::jsonb->'runtime') - ARRAY['container_id','started_at']) <> '{}'::jsonb
            OR jsonb_typeof(data::jsonb#>'{runtime,container_id}') IS DISTINCT FROM 'string'
            OR jsonb_typeof(data::jsonb#>'{runtime,started_at}') IS DISTINCT FROM 'string'
    ) THEN
        RAISE EXCEPTION 'Runtime binding migration blocked: unsupported legacy identity';
    END IF;
END
$$;
ALTER TABLE runtime_bindings
    ADD COLUMN stream_id text COLLATE "C",
    ADD COLUMN runner_id text COLLATE "C",
    ADD COLUMN ownership_epoch bigint,
    ADD COLUMN container_id text,
    ADD COLUMN started_at text,
    ADD COLUMN daemon_id text,
    ADD COLUMN endpoint text,
    ADD COLUMN workspace text;
UPDATE runtime_bindings SET
    stream_id=data::jsonb->>'stream_id',
    runner_id=data::jsonb->>'runner_id',
    ownership_epoch=(data::jsonb->>'ownership_epoch')::bigint,
    container_id=data::jsonb#>>'{runtime,container_id}',
    started_at=data::jsonb#>>'{runtime,started_at}',
    daemon_id=data::jsonb->>'daemon_id',
    endpoint=data::jsonb->>'endpoint',
    workspace=data::jsonb->>'workspace';
DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM runtime_bindings
        WHERE data::jsonb IS DISTINCT FROM jsonb_build_object(
            'command_id',command_id,'stream_id',stream_id,'runner_id',runner_id,
            'ownership_epoch',ownership_epoch,'runtime',jsonb_build_object(
                'container_id',container_id,'started_at',started_at),
            'daemon_id',daemon_id,'endpoint',endpoint,'workspace',workspace)
    ) THEN
        RAISE EXCEPTION 'Runtime binding migration blocked: relational round-trip differs from original';
    END IF;
END
$$;
ALTER TABLE runtime_bindings
    ALTER COLUMN stream_id SET NOT NULL,
    ALTER COLUMN runner_id SET NOT NULL,
    ALTER COLUMN ownership_epoch SET NOT NULL,
    ALTER COLUMN container_id SET NOT NULL,
    ALTER COLUMN started_at SET NOT NULL,
    ALTER COLUMN daemon_id SET NOT NULL,
    ALTER COLUMN endpoint SET NOT NULL,
    ALTER COLUMN workspace SET NOT NULL,
    ADD CONSTRAINT runtime_bindings_epoch CHECK(ownership_epoch>=0),
    DROP COLUMN data;
