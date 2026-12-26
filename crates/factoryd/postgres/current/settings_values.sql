-- Current encrypted settings and scoped grants.
CREATE TABLE settings_values (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    project_id text COLLATE "C" REFERENCES projects(id) ON DELETE CASCADE,
    key text COLLATE "C" NOT NULL CHECK (key ~ '^[A-Z][A-Z0-9_]{0,63}$'),
    description text NOT NULL,
    value_text text,
    ciphertext bytea CHECK (octet_length(ciphertext) >= 28),
    CHECK ((value_text IS NULL) <> (ciphertext IS NULL)),
    UNIQUE NULLS NOT DISTINCT (project_id, key)
);

CREATE TABLE settings_value_projects (
    entry_id bigint REFERENCES settings_values(id) ON DELETE CASCADE,
    project_id text COLLATE "C" REFERENCES projects(id) ON DELETE CASCADE,
    PRIMARY KEY (entry_id, project_id)
);
CREATE INDEX settings_value_projects_by_project ON settings_value_projects(project_id, entry_id);
CREATE FUNCTION factory_require_global_value() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM settings_values WHERE id=NEW.entry_id AND project_id IS NULL) THEN
        RAISE EXCEPTION 'Only Factory entries may have project grants';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER require_global_value BEFORE INSERT OR UPDATE ON settings_value_projects
    FOR EACH ROW EXECUTE FUNCTION factory_require_global_value();

CREATE TABLE settings_value_consumers (
    entry_id bigint REFERENCES settings_values(id) ON DELETE CASCADE,
    consumer_type text NOT NULL CHECK (consumer_type IN ('agent','workflow')),
    consumer text COLLATE "C" NOT NULL,
    PRIMARY KEY (entry_id, consumer_type, consumer)
);

CREATE TABLE settings_value_run_grants (
    command_id text COLLATE "C" PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
    registration_id text,
    token_hash bytea NOT NULL CHECK(octet_length(token_hash)=32),
    context_hash bytea NOT NULL CHECK(octet_length(context_hash)=32)
);
CREATE FUNCTION factory_expire_value_grant() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM settings_value_run_grants WHERE command_id=NEW.id;
    RETURN NEW;
END;
$$;
CREATE TRIGGER expire_value_grant AFTER UPDATE OF state ON commands
    FOR EACH ROW WHEN (OLD.state='accepted' AND NEW.state<>'accepted') EXECUTE FUNCTION factory_expire_value_grant();

CREATE TABLE release_github_steps (
    release_id text COLLATE "C" PRIMARY KEY REFERENCES project_releases(id) ON DELETE CASCADE,
    token_key text NOT NULL,
    tag_key text NOT NULL,
    started boolean NOT NULL DEFAULT false
);
