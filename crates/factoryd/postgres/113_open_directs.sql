UPDATE directs SET state='open' WHERE state='archiving';

-- A Direct can be the source of more than one Intent. Each Intent still has
-- at most one originating Direct and one optional snapshot.
ALTER TABLE direct_result_intents DROP CONSTRAINT direct_result_intents_pkey;
ALTER TABLE direct_result_intents ADD PRIMARY KEY USING INDEX direct_result_intents_ticket;
CREATE INDEX direct_result_intents_direct ON direct_result_intents(direct_id);
