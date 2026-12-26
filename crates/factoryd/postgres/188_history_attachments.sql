-- Schema 187 added closed receipt contracts after attachment interning shipped.
-- Bring only those new relations onto the same authoritative byte store. Old
-- inline bytes remain readable until the existing bounded normalizer visits
-- them; startup never enumerates, rewrites or replays historical records.
DO $$
DECLARE relation record; invariant record;
BEGIN
    FOR relation IN SELECT c.table_name FROM information_schema.columns c
        WHERE c.table_schema=current_schema() AND c.column_name='data_value'
          AND c.data_type='bytea' AND c.table_name ~ '^history_.*_(images|files)$'
          AND NOT EXISTS(SELECT 1 FROM information_schema.columns d
              WHERE d.table_schema=c.table_schema AND d.table_name=c.table_name AND d.column_name='data_digest')
        ORDER BY c.table_name
    LOOP
        FOR invariant IN
            SELECT c.conname FROM pg_constraint c
            JOIN pg_attribute value_column ON value_column.attrelid=c.conrelid AND value_column.attname='data_value'
            JOIN pg_attribute presence_column ON presence_column.attrelid=c.conrelid AND presence_column.attname='data_present'
            WHERE c.conrelid=format('%I.%I',current_schema(),relation.table_name)::regclass
                AND c.contype='c' AND cardinality(c.conkey)=2
                AND c.conkey @> ARRAY[value_column.attnum,presence_column.attnum]::smallint[]
        LOOP
            EXECUTE format('ALTER TABLE %I DROP CONSTRAINT %I',relation.table_name,invariant.conname);
        END LOOP;
        EXECUTE format('ALTER TABLE %I ADD COLUMN data_digest bytea REFERENCES history_attachment_blobs(digest)',relation.table_name);
        EXECUTE format('CREATE INDEX %I ON %I(data_digest)','history_attachment_'||md5(relation.table_name),relation.table_name);
        EXECUTE format('CREATE INDEX %I ON %I(version_id) WHERE data_value IS NOT NULL',
            'history_attachment_pending_'||md5(relation.table_name),relation.table_name);
        EXECUTE format('CREATE TRIGGER history_attachment_intern BEFORE INSERT OR UPDATE OF data_value,data_digest ON %I
            FOR EACH ROW EXECUTE FUNCTION factory_history_attachment_intern()',relation.table_name);
        EXECUTE format('ALTER TABLE %I ADD CONSTRAINT history_attachment_single_copy
            CHECK ((data_value IS NULL OR data_digest IS NULL) AND
                (data_value IS NOT NULL OR data_digest IS NOT NULL)=COALESCE(data_present,false))',relation.table_name);
        EXECUTE format('CREATE TRIGGER history_attachment_collect AFTER DELETE OR UPDATE ON %I
            FOR EACH ROW EXECUTE FUNCTION factory_history_attachment_collect()',relation.table_name);
    END LOOP;
END $$;
