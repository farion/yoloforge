-- Checkout progress changes the observed Sync display, not command admission.
-- Validation/integration rows already invalidate their own workflow inputs.
CREATE FUNCTION factory_background_sync_source() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    IF TG_OP='UPDATE' AND (OLD.head,OLD.bootstrap_ms) IS NOT DISTINCT FROM (NEW.head,NEW.bootstrap_ms) THEN
        PERFORM factory_background_enqueue('desktop',NEW.project_id);
        RETURN NEW;
    END IF;
    IF TG_OP='DELETE' THEN
        PERFORM factory_background_project(OLD.project_id);
        RETURN OLD;
    END IF;
    PERFORM factory_background_project(NEW.project_id);
    RETURN NEW;
END $$;
DROP TRIGGER background_project_sync ON project_sync;
CREATE TRIGGER background_project_sync AFTER INSERT OR UPDATE OR DELETE ON project_sync
    FOR EACH ROW EXECUTE FUNCTION factory_background_sync_source();
