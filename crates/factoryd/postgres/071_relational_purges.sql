-- Input purge jobs own an ordered set of command identities. Store those
-- relationships directly, not as serialized job documents.
DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM input_purge_jobs
        WHERE jsonb_typeof(data::jsonb) IS DISTINCT FROM 'object'
            OR (data::jsonb - ARRAY['request_id','ticket_id','runner_id','commands']) <> '{}'::jsonb
            OR NOT (data::jsonb ?& ARRAY['request_id','ticket_id','runner_id','commands'])
            OR data::jsonb->>'request_id' IS DISTINCT FROM request_id
            OR data::jsonb->>'ticket_id' IS DISTINCT FROM ticket_id
            OR data::jsonb->>'runner_id' IS DISTINCT FROM runner_id
            OR jsonb_typeof(data::jsonb->'commands') IS DISTINCT FROM 'array'
    ) THEN
        RAISE EXCEPTION 'Purge job migration blocked: unsupported legacy job';
    END IF;
    IF EXISTS (
        SELECT 1 FROM input_purge_jobs j,
            LATERAL jsonb_array_elements(j.data::jsonb->'commands') c
        WHERE jsonb_typeof(c) IS DISTINCT FROM 'object'
            OR (c - ARRAY['id','root','ownership_epoch','may_have_session']) <> '{}'::jsonb
            OR NOT (c ?& ARRAY['id','root','ownership_epoch','may_have_session'])
            OR jsonb_typeof(c->'id') IS DISTINCT FROM 'string'
            OR jsonb_typeof(c->'root') IS DISTINCT FROM 'string'
            OR jsonb_typeof(c->'ownership_epoch') IS DISTINCT FROM 'number'
            OR jsonb_typeof(c->'may_have_session') IS DISTINCT FROM 'boolean'
    ) THEN
        RAISE EXCEPTION 'Purge job migration blocked: unsupported legacy command';
    END IF;
END
$$;

CREATE TABLE input_purge_job_commands (
    request_id text COLLATE "C" NOT NULL REFERENCES input_purge_jobs(request_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    command_id text COLLATE "C" NOT NULL,
    root_command_id text COLLATE "C" NOT NULL,
    ownership_epoch bigint NOT NULL CHECK(ownership_epoch>=0),
    may_have_session boolean NOT NULL,
    PRIMARY KEY(request_id,position)
);
INSERT INTO input_purge_job_commands
    (request_id,position,command_id,root_command_id,ownership_epoch,may_have_session)
SELECT j.request_id, c.position-1, c.doc->>'id', c.doc->>'root',
    (c.doc->>'ownership_epoch')::bigint, (c.doc->>'may_have_session')::boolean
FROM input_purge_jobs j, LATERAL
    jsonb_array_elements(j.data::jsonb->'commands') WITH ORDINALITY c(doc,position);

DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM input_purge_jobs j
        WHERE j.data::jsonb IS DISTINCT FROM jsonb_build_object(
            'request_id',j.request_id,'ticket_id',j.ticket_id,'runner_id',j.runner_id,
            'commands',COALESCE((
                SELECT jsonb_agg(jsonb_build_object(
                    'id',c.command_id,'root',c.root_command_id,
                    'ownership_epoch',c.ownership_epoch,'may_have_session',c.may_have_session)
                    ORDER BY c.position)
                FROM input_purge_job_commands c WHERE c.request_id=j.request_id
            ),'[]'::jsonb))
    ) THEN
        RAISE EXCEPTION 'Purge job migration blocked: relational round-trip differs from original';
    END IF;
END
$$;
ALTER TABLE input_purge_jobs DROP COLUMN data;
