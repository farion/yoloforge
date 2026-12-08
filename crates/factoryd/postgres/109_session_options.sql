ALTER TABLE directs ADD COLUMN deleted boolean NOT NULL DEFAULT false;

CREATE TABLE session_model_overrides (
    root_id text PRIMARY KEY REFERENCES commands(id),
    access_id text NOT NULL,
    model_id text NOT NULL
);

-- The parent row distinguishes an explicit empty selection from inheritance.
CREATE TABLE session_mcp_overrides (
    root_id text PRIMARY KEY REFERENCES commands(id)
);
CREATE TABLE session_optional_mcps (
    root_id text NOT NULL REFERENCES session_mcp_overrides(root_id) ON DELETE CASCADE,
    mcp_id text NOT NULL,
    PRIMARY KEY (root_id, mcp_id)
);
