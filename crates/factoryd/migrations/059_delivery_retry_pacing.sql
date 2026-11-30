-- Existing long cooldowns must not survive the change in retry policy.
UPDATE delivery_retries SET next_ms = 0;
PRAGMA user_version=59;
