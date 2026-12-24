-- No backfill: read-only Chat access never implies administrative authority.
CREATE TABLE IF NOT EXISTS chat_admin_grants (
    root_id text PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
    revision bigint NOT NULL CHECK (revision > 0)
);
CREATE TABLE IF NOT EXISTS chat_admin_permissions (
    root_id text NOT NULL REFERENCES chat_admin_grants(root_id) ON DELETE CASCADE,
    capability text NOT NULL CHECK (capability IN
        ('intents','transitions','sessions','project_settings','factory_models','grants')),
    resource_id text NOT NULL,
    PRIMARY KEY (root_id, capability, resource_id)
);
