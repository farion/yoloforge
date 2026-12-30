-- A stopped automatic repair may subsequently be resolved by a user.
-- A NULL request consumes the outcome without waking a closed chat.
CREATE TABLE direct_feedback(
    ticket_id text REFERENCES direct_result_intents(ticket_id) ON DELETE CASCADE,
    outcome text NOT NULL CHECK(outcome IN ('final','failed')),
    request_id text UNIQUE,
    PRIMARY KEY(ticket_id,outcome)
);
