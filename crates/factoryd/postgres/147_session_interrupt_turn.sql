ALTER TABLE session_interrupts
    ADD COLUMN turn_busy DOUBLE PRECISION,
    ADD COLUMN turn_pinned BOOLEAN NOT NULL DEFAULT FALSE,
    ADD CONSTRAINT session_interrupt_turn_pin CHECK (turn_pinned OR turn_busy IS NULL);
