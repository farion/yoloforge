-- Runner archive authority. The Archive Cursor is typed state, never a JSON
-- document. This replaces the commands.archive_* header columns.
-- u64 values are canonical decimal TEXT: SQLite INTEGER is signed and would
-- truncate values above 9223372036854775807.
CREATE TABLE archive_cursors (
    command_id TEXT PRIMARY KEY NOT NULL REFERENCES commands(id) ON DELETE CASCADE,
    native_archived INTEGER NOT NULL CHECK(native_archived IN (0,1)),
    supplement_scan_complete INTEGER NOT NULL CHECK(supplement_scan_complete IN (0,1)),
    supplement_after TEXT NOT NULL CHECK(
        length(supplement_after) BETWEEN 1 AND 20 AND supplement_after NOT GLOB '*[^0-9]*'
        AND (supplement_after='0' OR substr(supplement_after,1,1)<>'0')
        AND (length(supplement_after)<20 OR supplement_after<='18446744073709551615')),
    -- Fixed width: lexicographic order and comparison equal u64 order.
    retry_after_ms TEXT NOT NULL CHECK(
        length(retry_after_ms)=20 AND retry_after_ms NOT GLOB '*[^0-9]*'),
    backfill_failures INTEGER NOT NULL CHECK(backfill_failures BETWEEN 0 AND 255),
    backfill_error TEXT NOT NULL,
    revision TEXT NOT NULL CHECK(
        length(revision) BETWEEN 1 AND 20 AND revision NOT GLOB '*[^0-9]*'
        AND (revision='0' OR substr(revision,1,1)<>'0')
        AND (length(revision)<20 OR revision<='18446744073709551615')),
    "next" TEXT,
    final_scan INTEGER NOT NULL CHECK(final_scan IN (0,1)),
    native_final_page_queued INTEGER NOT NULL CHECK(native_final_page_queued IN (0,1)),
    finished INTEGER NOT NULL CHECK(finished IN (0,1))
);
CREATE INDEX archive_cursors_retry ON archive_cursors(retry_after_ms);

-- The durable outbox batch slot, one row per command so every save touches it
-- atomically. batch_present=1 means messages are replayed byte-for-byte until
-- Factory confirms the revision; messages live in the archive_native relation.
CREATE TABLE archive_outbox (
    command_id TEXT PRIMARY KEY NOT NULL REFERENCES archive_cursors(command_id) ON DELETE CASCADE,
    batch_present INTEGER NOT NULL CHECK(batch_present IN (0,1)),
    session_id TEXT,
    revision TEXT CHECK(revision IS NULL OR (
        length(revision) BETWEEN 1 AND 20 AND revision NOT GLOB '*[^0-9]*'
        AND (revision='0' OR substr(revision,1,1)<>'0')
        AND (length(revision)<20 OR revision<='18446744073709551615'))),
    captured_ms TEXT CHECK(captured_ms IS NULL OR (
        length(captured_ms) BETWEEN 1 AND 20 AND captured_ms NOT GLOB '*[^0-9]*'
        AND (captured_ms='0' OR substr(captured_ms,1,1)<>'0')
        AND (length(captured_ms)<20 OR captured_ms<='18446744073709551615'))),
    final_scan_complete INTEGER CHECK(final_scan_complete IS NULL OR final_scan_complete IN (0,1)),
    CHECK((batch_present=0 AND session_id IS NULL AND revision IS NULL
           AND captured_ms IS NULL AND final_scan_complete IS NULL)
       OR (batch_present=1 AND session_id IS NOT NULL AND revision IS NOT NULL
           AND captured_ms IS NOT NULL AND final_scan_complete IS NOT NULL))
);

-- Spooled archive files. "received" is the acknowledged byte offset; a blob is
-- incomplete exactly while received < bytes (canonical decimal comparison).
CREATE TABLE archive_blobs (
    command_id TEXT NOT NULL REFERENCES archive_cursors(command_id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position>=0),
    sha256 TEXT NOT NULL,
    -- Fixed width: "received" < "bytes" is the exact u64 incomplete test.
    bytes TEXT NOT NULL CHECK(length(bytes)=20 AND bytes NOT GLOB '*[^0-9]*'),
    uri TEXT NOT NULL,
    name TEXT NOT NULL,
    mime TEXT NOT NULL,
    message_id TEXT NOT NULL,
    source_revision TEXT NOT NULL CHECK(
        length(source_revision) BETWEEN 1 AND 20 AND source_revision NOT GLOB '*[^0-9]*'
        AND (source_revision='0' OR substr(source_revision,1,1)<>'0')
        AND (length(source_revision)<20 OR source_revision<='18446744073709551615')),
    captured_ms TEXT NOT NULL CHECK(
        length(captured_ms) BETWEEN 1 AND 20 AND captured_ms NOT GLOB '*[^0-9]*'
        AND (captured_ms='0' OR substr(captured_ms,1,1)<>'0')
        AND (length(captured_ms)<20 OR captured_ms<='18446744073709551615')),
    received TEXT NOT NULL CHECK(length(received)=20 AND received NOT GLOB '*[^0-9]*'),
    spool_path TEXT NOT NULL,
    PRIMARY KEY(command_id,position),
    CHECK(received<=bytes)
);

-- Runner augmentation of a native message: the typed __yoloforge_files_v1 list.
-- The header preserves an explicitly present empty list; entries keep JSON
-- presence for optional fields: 0 absent, 1 null, 2 value.
CREATE TABLE archive_native_attachments (
    command_id TEXT NOT NULL,
    message_ordinal INTEGER NOT NULL CHECK(message_ordinal>=0),
    item_count INTEGER NOT NULL CHECK(item_count>=0),
    PRIMARY KEY(command_id,message_ordinal),
    FOREIGN KEY(command_id,message_ordinal) REFERENCES archive_native(command_id,message_ordinal) ON DELETE CASCADE
);
CREATE TABLE archive_native_attachment_entries (
    command_id TEXT NOT NULL,
    message_ordinal INTEGER NOT NULL,
    position INTEGER NOT NULL CHECK(position>=0),
    uri TEXT NOT NULL,
    name TEXT NOT NULL,
    mime TEXT NOT NULL,
    status TEXT NOT NULL,
    sha256_state INTEGER NOT NULL CHECK(sha256_state IN (0,1,2)),
    sha256 TEXT,
    data_state INTEGER NOT NULL CHECK(data_state IN (0,1,2)),
    data TEXT,
    PRIMARY KEY(command_id,message_ordinal,position),
    FOREIGN KEY(command_id,message_ordinal) REFERENCES archive_native_attachments(command_id,message_ordinal) ON DELETE CASCADE,
    CHECK((sha256_state IN (0,1) AND sha256 IS NULL) OR (sha256_state=2 AND sha256 IS NOT NULL)),
    CHECK((data_state IN (0,1) AND data IS NULL) OR (data_state=2 AND data IS NOT NULL))
);

-- Runner-synthesized publication receipt message. unix_ms is also the native
-- time.created value and is repeated here as an exact u64.
CREATE TABLE archive_native_publication (
    command_id TEXT NOT NULL,
    message_ordinal INTEGER NOT NULL CHECK(message_ordinal>=0),
    unix_ms TEXT NOT NULL CHECK(
        length(unix_ms) BETWEEN 1 AND 20 AND unix_ms NOT GLOB '*[^0-9]*'
        AND (unix_ms='0' OR substr(unix_ms,1,1)<>'0')
        AND (length(unix_ms)<20 OR unix_ms<='18446744073709551615')),
    outcome TEXT NOT NULL CHECK(outcome IN ('local','managed','blocked','not_published')),
    PRIMARY KEY(command_id,message_ordinal),
    FOREIGN KEY(command_id,message_ordinal) REFERENCES archive_native(command_id,message_ordinal) ON DELETE CASCADE
);
