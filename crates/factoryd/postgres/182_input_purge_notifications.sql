-- Input purge receivers share the committed maintenance invalidation feed.
CREATE TRIGGER maintenance_input_purge_jobs AFTER INSERT OR UPDATE OR DELETE ON input_purge_jobs
    FOR EACH ROW EXECUTE FUNCTION factory_maintenance_notify();
