-- Merger capability is not another lease; the owning Runner contact is authoritative.
ALTER TABLE factory_merger_workers DROP COLUMN seen_ms;

-- Recovery and policy membership are inputs, independent of lease renewal.
CREATE TRIGGER background_local_project_recovery AFTER INSERT OR UPDATE OR DELETE ON local_project_recovery
    FOR EACH ROW EXECUTE FUNCTION factory_background_command_source();
CREATE TRIGGER background_scheduler_policy_runners AFTER INSERT OR UPDATE OR DELETE ON scheduler_policy_runners
    FOR EACH ROW EXECUTE FUNCTION factory_background_project_source();
