ALTER TABLE history_task_edit
    ADD COLUMN IF NOT EXISTS grill_me_present boolean,
    ADD COLUMN IF NOT EXISTS grill_me_value boolean CHECK (
        (grill_me_present IS TRUE) = (grill_me_value IS NOT NULL)
    );
