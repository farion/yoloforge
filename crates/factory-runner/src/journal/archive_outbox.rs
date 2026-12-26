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
    native_archive::{ArchiveColumn, ArchiveKind as K, ArchiveTable, NativeArchiveMessage, TABLES, LEGACY_TABLES},
    *,
};
use rusqlite::{
    params, types::Value as SqlValue, Connection, OptionalExtension, Row, Transaction,
};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub(super) const DDL: &str = concat!(
    include_str!("archive_outbox.sql"),
    "\n",
    include_str!("archive_native.sql")
);

pub(super) fn migrate_native_payload(tx:&Transaction<'_>)->Result<()> {
    let present:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('archive_native')
        WHERE name='native_payload_state')",[],|row|row.get(0))?;
    if !present {tx.execute_batch(include_str!("archive_native_payload.sql"))?;}
    migrate_metadata_payload(tx)?;
    Ok(())
}

pub(super) fn migrate_metadata_payload(tx:&Transaction<'_>)->Result<()> {
    let present:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('archive_native')
        WHERE name='metadata_payload_state')",[],|row|row.get(0))?;
    if !present {tx.execute_batch(include_str!("archive_metadata_payload.sql"))?;}
    Ok(())
}

pub(super) fn migrate_generic_storage(tx:&Transaction<'_>)->Result<()> {
    let legacy:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('archive_native_content')
        WHERE name='state_state')",[],|row|row.get(0))?;
    if !legacy {return Ok(());}
    migrate_native_payload(tx)?;
    tx.execute_batch(&include_str!("archive_native_legacy.sql")
        .replace("CREATE TABLE ","CREATE TABLE IF NOT EXISTS "))?;
    for table in LEGACY_TABLES {
        let known=tx.prepare(&format!("SELECT name FROM pragma_table_info('{}')",table.name))?
            .query_map([],|row|row.get::<_,String>(0))?.collect::<rusqlite::Result<std::collections::BTreeSet<_>>>()?;
        for column in table.columns {
            for (suffix,kind) in slots(column.kind) {
                let name=format!("{}_{suffix}",column.name);
                if known.contains(&name) {continue;}
                let kind=match kind {
                    Slot::State=>"INTEGER NOT NULL DEFAULT 0",Slot::Utf8=>"BLOB",
                    Slot::Unsigned=>"TEXT",Slot::Real=>"REAL",_=>"INTEGER",
                };
                tx.execute_batch(&format!("ALTER TABLE {} ADD COLUMN \"{name}\" {kind}",table.name))?;
            }
        }
    }
    let augmentations=["archive_native_attachments","archive_native_attachment_entries","archive_native_publication"];
    for table in augmentations {
        tx.execute_batch(&format!("CREATE TEMP TABLE migration_{table} AS SELECT * FROM {table}"))?;
    }
    let commands=tx.prepare("SELECT DISTINCT command_id FROM archive_native ORDER BY command_id")?
        .query_map([],|row|row.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for command in commands {
        let command=command.parse::<CommandId>()?;
        let originals=load_native_layout(tx,command,LEGACY_TABLES)?;
        let values=originals.iter().map(|row|row.value.clone()).collect::<Vec<_>>();
        tx.execute("DELETE FROM archive_native WHERE command_id=?1",[command.to_string()])?;
        save_native(tx,command,&values)?;
        let restored=load_native(tx,command)?;
        ensure!(restored.len()==originals.len() && originals.iter().zip(restored).all(|(old,new)|
            old.ordinal==new.ordinal && native_value_exact_eq(&old.value,&new.value)),
            "Native archive migration changed a message; original retained by rollback");
    }
    // Rebuild just the native relations. This removes obsolete SQLite columns
    // together with their old checks, without retaining an adapter-data copy.
    tx.execute_batch(&include_str!("archive_native.sql").replace("archive_native","archive_next"))?;
    for table in TABLES {
        let mut columns=vec!["command_id".to_owned(),"message_ordinal".to_owned()];
        if table.parent.is_none() {columns.extend(["native_id_present".into(),"message_id".into()]);}
        columns.extend(table.positions.iter().map(|name|(*name).to_owned()));
        for column in table.columns {
            columns.extend(slots(column.kind).into_iter().map(|(suffix,_)|format!("{}_{suffix}",column.name)));
        }
        let columns=columns.iter().map(|name|format!("\"{name}\"")).collect::<Vec<_>>().join(",");
        let next=table.name.replacen("archive_native","archive_next",1);
        tx.execute_batch(&format!("INSERT INTO {next}({columns}) SELECT {columns} FROM {}",table.name))?;
    }
    for table in TABLES.iter().rev().filter(|table|!LEGACY_TABLES.iter().any(|old|old.name==table.name)) {
        tx.execute_batch(&format!("DROP TABLE {}",table.name))?;
    }
    for table in LEGACY_TABLES.iter().rev() {
        tx.execute_batch(&format!("DROP TABLE {}",table.name))?;
    }
    for table in TABLES {
        let next=table.name.replacen("archive_native","archive_next",1);
        tx.execute_batch(&format!("ALTER TABLE {next} RENAME TO {}",table.name))?;
    }
    for table in augmentations {
        tx.execute_batch(&format!("INSERT INTO {table} SELECT * FROM migration_{table}"))?;
        let changed:i64=tx.query_row(&format!("SELECT COUNT(*) FROM (
            SELECT * FROM migration_{table} EXCEPT SELECT * FROM {table})"),[],|row|row.get(0))?;
        ensure!(changed==0,"Archive augmentation changed during migration");
        tx.execute_batch(&format!("DROP TABLE migration_{table}"))?;
    }
    let violations:i64=tx.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check",[],|row|row.get(0))?;
    ensure!(violations==0,"Archive migration violated relational ownership");
    Ok(())
}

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

#[path = "archive_outbox/cells.rs"]
mod cells;
#[path = "archive_outbox/native_messages.rs"]
mod native_messages;
#[path = "archive_outbox/attachments.rs"]
mod attachments;
#[path = "archive_outbox/publications.rs"]
mod publications;
#[path = "archive_outbox/read.rs"]
mod read;
#[path = "archive_outbox/write.rs"]
mod write;
use cells::slots;
use cells::encode;
use cells::decode;
use native_messages::save_native;
use native_messages::load_native;
use native_messages::load_native_layout;
use attachments::stored_files;
use attachments::save_attachments;
use attachments::load_attachments;
use publications::publication;
use publications::save_publication;
use publications::load_publications;
pub(super) use read::load;
use write::bind_message_identity;
pub(super) use write::save;
