-- Frozen schema-166 relation declaration. Generator input only; never executed by bootstrap.
CREATE TABLE history_bundle_receipt (
    version_id bigserial PRIMARY KEY,
    event_sequence bigint UNIQUE REFERENCES events(sequence) ON DELETE CASCADE,
    request_id text COLLATE "C" UNIQUE REFERENCES requests(id) ON DELETE CASCADE,
    CHECK((event_sequence IS NULL)<>(request_id IS NULL)),
    history_kind text NOT NULL DEFAULT 'BundleReceipt' CHECK(history_kind='BundleReceipt'),
    FOREIGN KEY(event_sequence,history_kind) REFERENCES events(sequence,history_kind) ON DELETE CASCADE,
    FOREIGN KEY(request_id,history_kind) REFERENCES requests(id,history_kind) ON DELETE CASCADE,
    record_root_present boolean,
    sha256_present boolean,
    sha256_value bytea,
    CHECK(sha256_present IS TRUE OR sha256_value IS NULL),
    CHECK(sha256_present IS NOT TRUE OR sha256_value IS NOT NULL),
    bytes_present boolean,
    bytes_value numeric(20,0),
    CHECK(bytes_present IS TRUE OR bytes_value IS NULL),
    CHECK(bytes_present IS NOT TRUE OR bytes_value IS NOT NULL),
    CHECK(bytes_value BETWEEN 0 AND 18446744073709551615)
);
