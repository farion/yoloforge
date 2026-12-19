-- Historical image/file wire bytes are immutable and shared across versions.
-- Keep exact original bytes (including base64 spelling), not a mutable reference
-- to a current Ticket/Command attachment. There is only one stored byte copy.
CREATE TABLE history_attachment_blobs (
    digest bytea PRIMARY KEY CHECK (octet_length(digest)=32),
    content bytea NOT NULL CHECK (sha256(content)=digest)
);

CREATE FUNCTION factory_history_attachment_intern() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE calculated bytea; original bytea;
BEGIN
    IF NEW.data_value IS NOT NULL THEN
        calculated := sha256(NEW.data_value);
        EXECUTE format('INSERT INTO %I.history_attachment_blobs(digest,content)
            VALUES($1,$2) ON CONFLICT(digest) DO NOTHING',TG_TABLE_SCHEMA)
            USING calculated,NEW.data_value;
        EXECUTE format('SELECT content FROM %I.history_attachment_blobs WHERE digest=$1',
            TG_TABLE_SCHEMA) INTO original USING calculated;
        IF original IS DISTINCT FROM NEW.data_value THEN
            RAISE EXCEPTION 'Historical attachment digest conflicts with original bytes';
        END IF;
        NEW.data_digest := calculated;
        NEW.data_value := NULL;
    END IF;
    RETURN NEW;
END $$;

-- Explicit historical erasure must also erase an original's last shared copy.
-- Foreign keys protect all remaining versions; indexes make collection scoped.
CREATE FUNCTION factory_history_attachment_collect() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE relation record; referenced boolean; released bytea;
BEGIN
    released := OLD.data_digest;
    IF released IS NULL THEN RETURN NULL; END IF;
    IF TG_OP='UPDATE' THEN
        IF NEW.data_digest IS NOT DISTINCT FROM released THEN RETURN NULL; END IF;
    END IF;
    FOR relation IN SELECT table_name FROM information_schema.columns
        WHERE table_schema=TG_TABLE_SCHEMA AND column_name='data_digest'
          AND table_name ~ '^history_.*_(images|files)$'
    LOOP
        EXECUTE format('SELECT EXISTS(SELECT 1 FROM %I.%I WHERE data_digest=$1)',
            TG_TABLE_SCHEMA,relation.table_name) INTO referenced USING released;
        IF referenced THEN RETURN NULL; END IF;
    END LOOP;
    EXECUTE format('DELETE FROM %I.history_attachment_blobs WHERE digest=$1',TG_TABLE_SCHEMA)
        USING released;
    RETURN NULL;
END $$;

DO $$
DECLARE relation record; invariant record;
BEGIN
    FOR relation IN SELECT table_name FROM information_schema.columns
        WHERE table_schema=current_schema() AND column_name='data_value'
          AND data_type='bytea' AND table_name ~ '^history_.*_(images|files)$'
        ORDER BY table_name
    LOOP
        -- Replace the two generated inline-value presence checks. Keeping them
        -- would reject every normalized row with data_present=true.
        FOR invariant IN
            SELECT c.conname FROM pg_constraint c
            JOIN pg_attribute value_column ON value_column.attrelid=c.conrelid
                AND value_column.attname='data_value'
            JOIN pg_attribute presence_column ON presence_column.attrelid=c.conrelid
                AND presence_column.attname='data_present'
            WHERE c.conrelid=format('%I.%I',current_schema(),relation.table_name)::regclass
                AND c.contype='c' AND cardinality(c.conkey)=2
                AND c.conkey @> ARRAY[value_column.attnum,presence_column.attnum]::smallint[]
        LOOP
            EXECUTE format('ALTER TABLE %I DROP CONSTRAINT %I',relation.table_name,invariant.conname);
        END LOOP;
        EXECUTE format('ALTER TABLE %I ADD COLUMN data_digest bytea
            REFERENCES history_attachment_blobs(digest)',relation.table_name);
        EXECUTE format('CREATE INDEX %I ON %I(data_digest)',
            'history_attachment_'||md5(relation.table_name),relation.table_name);
        EXECUTE format('CREATE INDEX %I ON %I(version_id) WHERE data_value IS NOT NULL',
            'history_attachment_pending_'||md5(relation.table_name),relation.table_name);
        EXECUTE format('CREATE TRIGGER history_attachment_intern
            BEFORE INSERT OR UPDATE OF data_value,data_digest ON %I
            FOR EACH ROW EXECUTE FUNCTION factory_history_attachment_intern()',relation.table_name);
        -- Old rows remain readable until the automatic, bounded background
        -- normalizer visits them. Startup never rewrites multi-GiB histories.
        -- A row contains either original bytes OR a foreign key, never both.
        EXECUTE format('ALTER TABLE %I ADD CONSTRAINT history_attachment_single_copy
            CHECK ((data_value IS NULL OR data_digest IS NULL) AND
                (data_value IS NOT NULL OR data_digest IS NOT NULL)=COALESCE(data_present,false))',
            relation.table_name);
        EXECUTE format('CREATE TRIGGER history_attachment_collect
            AFTER DELETE OR UPDATE ON %I
            FOR EACH ROW EXECUTE FUNCTION factory_history_attachment_collect()',relation.table_name);
    END LOOP;
END $$;
