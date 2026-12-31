//! Relational persistence for the runner archive cursor, the pending native
//! outbox batch and spooled blob progress.
//!
//! The pending messages are stored through the closed
//! `factory_core::native_archive::TABLES` contract: every scalar keeps its JSON
//! presence (absent/null/present), UTF-8 scalar bytes are BLOBs so NUL survives,
//! u64 numbers that SQLite cannot hold in a signed INTEGER are decimal TEXT, and
//! every collection is a typed child relation. Open tool/native/metadata
//! attributes use the shared typed value relations, never JSON columns.
//!
//! `archive_cursors` replaces the former `commands.archive_*` header columns.
//! With `c` the command row and `a` its cursor row, the list predicates are:
//!
//! ```sql
//! -- archive_finished
//! COALESCE((SELECT a.finished FROM archive_cursors a WHERE a.command_id=c.id),0)=1
//! -- archive_supplement_complete
//! COALESCE((SELECT a.supplement_scan_complete FROM archive_cursors a WHERE a.command_id=c.id),0)=1
//! -- archive_native_archived
//! COALESCE((SELECT a.native_archived FROM archive_cursors a WHERE a.command_id=c.id),0)=1
//! -- archive_has_incomplete_blobs
//! EXISTS(SELECT 1 FROM archive_blobs b WHERE b.command_id=c.id AND b.received<b.bytes)
//! -- archive_retry_after_ms<=?1 (pass ?1 as format!("{now:020}"))
//! COALESCE((SELECT a.retry_after_ms FROM archive_cursors a WHERE a.command_id=c.id),
//!          '00000000000000000000')<=?1
//! -- ORDER BY archive_retry_after_ms, rowid
//! ORDER BY COALESCE((SELECT a.retry_after_ms FROM archive_cursors a WHERE a.command_id=c.id),
//!                   '00000000000000000000'), c.rowid
//! ```
//!
//! `retry_after_ms`, blob `bytes` and blob `received` are fixed-width 20 digit
//! decimals, so text order and comparison are exactly u64 order. Other u64
//! fields are canonical decimal text and are only parsed back in Rust.

use super::Record;
use crate::{archive::Cursor, archive_blobs::Pending};
use anyhow::{anyhow, bail, ensure, Context, Result};
use factory_core::{
    native_archive::{ArchiveColumn, ArchiveKind as K, NativeArchiveMessage, TABLES},
    *,
};
use rusqlite::{params, types::Value as SqlValue, Connection, OptionalExtension, Row, Transaction};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub(super) const DDL: &str = concat!(
    include_str!("archive_outbox.sql"),
    "\n",
    include_str!("archive_native.sql"),
    include_str!("archive_native_children.sql")
);

// ============================================================================
// u64 text
// ============================================================================

/// Full-range u64 text used where SQL orders or compares the value.
fn ordered(value: u64) -> String {
    format!("{value:020}")
}

/// Canonical decimal text for u64 fields only read back into Rust.
fn exact(value: u64) -> String {
    value.to_string()
}

fn parse_u64(text: &str, field: &str) -> Result<u64> {
    text.parse()
        .with_context(|| format!("Invalid {field} in runner archive journal"))
}

// ============================================================================
// Native cells
// ============================================================================

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Slot {
    State,
    Utf8,
    Value,
    Signed,
    Unsigned,
    Real,
    NegativeZero,
}

// ============================================================================
// Native relation driver
// ============================================================================

struct StoredRow {
    ordinal: i64,
    positions: Vec<i64>,
    value: Value,
}

// ============================================================================
// Runner augmentations: attachment snapshots and publication receipts
// ============================================================================

struct StoredFile {
    file: ArchiveFile,
    sha256_state: u8,
    data_state: u8,
}

// ============================================================================
// Cursor, outbox and blobs
// ============================================================================

// Only root rows carry an outbox message identity. Child IDs are independent
// native originals and must never be compared with the root identity.

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
#[path = "../../tests/unit/journal/archive_outbox/tests.rs"]
mod tests;

#[path = "archive_outbox/attachments.rs"]
mod attachments;
#[path = "archive_outbox/cells.rs"]
mod cells;
#[path = "archive_outbox/native_messages.rs"]
mod native_messages;
#[path = "archive_outbox/publications.rs"]
mod publications;
#[path = "archive_outbox/read.rs"]
mod read;
#[path = "archive_outbox/write.rs"]
mod write;
use attachments::load_attachments;
use attachments::save_attachments;
use attachments::stored_files;
use cells::decode;
use cells::encode;
use cells::slots;
use native_messages::load_native;
use native_messages::save_native;
use publications::load_publications;
use publications::publication;
use publications::save_publication;
pub(super) use read::load;
use write::bind_message_identity;
pub(super) use write::save;
