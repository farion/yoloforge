-- Parse announcements when the log changes, never during a history read.
-- The generated value cannot diverge from truncated or replaced logs.
ALTER TABLE project_releases ADD COLUMN reported_tag text GENERATED ALWAYS AS (
    substring(log from '(?n)^Release (v[0-9]+\.[0-9]+\.[0-9]+): Bei einem Fehler nach dem Tag dasselbe Release mit RESUME_TAG=\1 wiederholen\.\r?$')
) STORED;

-- A renewed lease already has a wakeup at its previous deadline. The
-- orchestration worker rechecks expiry and schedules the new deadline then.
-- Log chunks and receipt IDs do not change scheduling or desktop counts.
DROP TRIGGER background_releases ON project_releases;
CREATE TRIGGER background_releases AFTER INSERT OR DELETE ON project_releases
    FOR EACH ROW EXECUTE FUNCTION factory_background_project_source();
CREATE TRIGGER background_release_change AFTER UPDATE ON project_releases
    FOR EACH ROW WHEN (
        NEW.lease_until < OLD.lease_until OR
        (NEW.active,NEW.status,NEW.cancelled,NEW.runner_id,NEW.registration,NEW.project_id,
         NEW.checkout_commit,NEW.checkout_dirty,NEW.finished_ms,NEW.failure_kind)
        IS DISTINCT FROM
        (OLD.active,OLD.status,OLD.cancelled,OLD.runner_id,OLD.registration,OLD.project_id,
         OLD.checkout_commit,OLD.checkout_dirty,OLD.finished_ms,OLD.failure_kind)
    ) EXECUTE FUNCTION factory_background_project_source();
