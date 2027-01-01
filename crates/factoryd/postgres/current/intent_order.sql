-- Ordered scheduler configuration, not a second execution queue.
CREATE TABLE scheduler_policy_intents (
    project_id text COLLATE "C" NOT NULL REFERENCES scheduler_policies(project_id) ON DELETE CASCADE,
    position bigint NOT NULL CHECK(position>=0),
    ticket_id text COLLATE "C" NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
    PRIMARY KEY(project_id,position),
    UNIQUE(ticket_id)
);
