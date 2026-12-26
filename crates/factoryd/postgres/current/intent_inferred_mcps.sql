-- Current inferred optional MCP selections.
CREATE TABLE intent_inferred_mcps (
    ticket_id text COLLATE "C" NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    mcp_id text COLLATE "C" NOT NULL,
    PRIMARY KEY (ticket_id, mcp_id)
);
