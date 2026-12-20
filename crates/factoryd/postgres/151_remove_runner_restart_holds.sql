-- Restarting a local Runner is an owner-requested process operation.
-- Historical work and pending jobs must not reserve or prevent that operation.
DROP TABLE IF EXISTS runner_restart_holds;
