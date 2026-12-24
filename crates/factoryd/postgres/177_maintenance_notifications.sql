-- Maintenance work uses the same committed invalidation feed as command work.
-- No auxiliary queue or recurring scanner: the existing rows remain authoritative.
CREATE FUNCTION factory_maintenance_notify() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP='UPDATE' AND OLD IS NOT DISTINCT FROM NEW THEN RETURN NEW; END IF;
    PERFORM pg_notify('factory_events',TG_TABLE_SCHEMA);
    IF TG_OP='DELETE' THEN RETURN OLD; ELSE RETURN NEW; END IF;
END $$;
CREATE TRIGGER maintenance_runtime_terminations AFTER INSERT OR UPDATE OR DELETE ON runtime_terminations
    FOR EACH ROW EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER maintenance_agent_sessions AFTER INSERT OR UPDATE OR DELETE ON project_agent_session_deletions
    FOR EACH ROW EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER maintenance_direct_discards AFTER INSERT OR UPDATE OR DELETE ON direct_worktree_discards
    FOR EACH ROW EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER maintenance_draft_resets AFTER INSERT OR UPDATE OR DELETE ON draft_resets
    FOR EACH ROW EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER maintenance_publication_holds AFTER INSERT OR UPDATE OR DELETE ON publication_recovery_holds
    FOR EACH ROW EXECUTE FUNCTION factory_maintenance_notify();
CREATE TRIGGER maintenance_archive_completion AFTER INSERT OR UPDATE OF final_scan_complete ON archive_status
    FOR EACH ROW WHEN (NEW.final_scan_complete) EXECUTE FUNCTION factory_maintenance_notify();
