-- Schema 209 replayed the 187 CREATE TABLE IF NOT EXISTS bridge after adding
-- SchedulerPolicy.intent_order to the receipt union. Existing receipt tables did not
-- receive the collection's presence column; all administration receipts bind it.
-- NULL preserves absence in historical receipts without rewriting their data.
ALTER TABLE history_chat_admin_mutation_receipt
    ADD COLUMN IF NOT EXISTS result_intent_order_present boolean;
