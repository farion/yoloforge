-- Ordered per-aggregate event history plus covering activity aggregation.
-- Do not index payloads: those dominate the event table's storage.
CREATE INDEX events_aggregate_kind_order
    ON events(aggregate_id,kind,sequence) INCLUDE(created_unix_ms);
DROP INDEX events_aggregate_kind;
CREATE INDEX events_kind_activity ON events(kind,aggregate_id,created_unix_ms);
UPDATE factory_schema SET version=61;
