-- Only the Factory inbox projection and its notification registrations are retired.
-- Questions, commands, intents, events and release data remain authoritative.
DROP TABLE inbox_entries, android_push_devices;
