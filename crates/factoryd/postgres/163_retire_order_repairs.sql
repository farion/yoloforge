-- Positions already captured with messages remain untouched. Legacy messages
-- without a source position retain their first archive identity as order.
-- No source lookups, re-enqueues or synthetic native positions.
DROP TABLE archive_order_repairs;
