-- Event subscribers wait for committed events, not a 250 ms database scan.
-- PostgreSQL delivers NOTIFY only after commit and discards it on rollback.
-- Include projection output and standalone journal writes as well as mutations.
CREATE FUNCTION factory_event_notify() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA);
    RETURN NEW;
END $$;
CREATE TRIGGER committed_event_notify AFTER INSERT ON events
    FOR EACH ROW EXECUTE FUNCTION factory_event_notify();
