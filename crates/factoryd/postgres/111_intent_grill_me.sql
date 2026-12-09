CREATE TABLE intent_interviews (
    ticket_id text PRIMARY KEY REFERENCES tickets(id) ON DELETE CASCADE
);

ALTER TABLE history_task_edit ADD COLUMN grill_me_present boolean,
    ADD COLUMN grill_me boolean;
