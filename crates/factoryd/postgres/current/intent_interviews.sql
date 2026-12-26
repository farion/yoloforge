-- Current interview marker.
CREATE TABLE intent_interviews (
    ticket_id text PRIMARY KEY REFERENCES tickets(id) ON DELETE CASCADE
);
