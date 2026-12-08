//! Relational persistence for the runner archive cursor, the pending native
//! outbox batch and spooled blob progress.
//!
//! The pending messages are stored through the closed
//! `factory_core::native_archive::TABLES` contract: every scalar keeps its JSON
//! presence (absent/null/present), UTF-8 scalar bytes are BLOBs so NUL survives,
//! u64 numbers that SQLite cannot hold in a signed INTEGER are decimal TEXT, and
//! every collection is a typed child relation. There is no generic value tree
//! and no JSON column in this schema.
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

pub(super) fn migrate_generic_storage(tx:&Transaction<'_>)->Result<()> {
    let legacy:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('archive_native_content')
        WHERE name='state_state')",[],|row|row.get(0))?;
    if !legacy {return Ok(());}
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

fn slots(kind: K) -> Vec<(&'static str, Slot)> {
    let mut out = vec![("state", Slot::State)];
    if matches!(kind, K::Text | K::ObjectText | K::NumberText) {
        out.push(("utf8", Slot::Utf8));
    }
    if matches!(kind, K::Bool) {
        out.push(("value", Slot::Value));
    }
    if matches!(kind, K::Number | K::NumberText | K::ObjectNumber) {
        out.push(("signed", Slot::Signed));
        out.push(("unsigned", Slot::Unsigned));
        out.push(("real", Slot::Real));
        out.push(("negative_zero", Slot::NegativeZero));
    }
    out
}

fn utf8_bytes(value: &Value) -> Result<Vec<u8>> {
    value
        .as_str()
        .map(|text| text.as_bytes().to_vec())
        .context("native archive text is not a string")
}

fn encode(column: &ArchiveColumn, value: Option<&Value>) -> Result<Vec<SqlValue>> {
    let mut out = vec![SqlValue::Null; slots(column.kind).len()];
    let Some(value) = value else {
        out[0] = SqlValue::Integer(0);
        return Ok(out);
    };
    if value.is_null() {
        out[0] = SqlValue::Integer(1);
        return Ok(out);
    }
    out[0] = SqlValue::Integer(2);
    match column.kind {
        K::Text => out[1] = SqlValue::Blob(utf8_bytes(value)?),
        K::ObjectText if value.is_string() => {
            out[0] = SqlValue::Integer(3);
            out[1] = SqlValue::Blob(utf8_bytes(value)?);
        }
        K::Bool => {
            out[1] = SqlValue::Integer(i64::from(
                value
                    .as_bool()
                    .context("native archive boolean is not a bool")?,
            ))
        }
        K::ObjectNumber if value.is_number() => {
            out[0] = SqlValue::Integer(3);
            encode_number(&mut out[1..], value)?;
        }
        K::Number => {
            encode_number(&mut out[1..], value)?;
        }
        K::NumberText => {
            if let Some(text) = value.as_str() {
                out[1] = SqlValue::Blob(text.as_bytes().to_vec());
            } else {
                encode_number(&mut out[2..], value)?;
            }
        }
        _ => {}
    }
    Ok(out)
}

/// The sparse negative-zero marker survives SQLite normalizing -0.0 to +0.0.
fn encode_number(slots: &mut [SqlValue], value: &Value) -> Result<()> {
    if let Some(number) = value.as_i64() {
        slots[0] = SqlValue::Integer(number);
    } else if let Some(number) = value.as_u64() {
        slots[1] = SqlValue::Text(number.to_string());
    } else if let Some(number) = value.as_f64() {
        slots[2] = SqlValue::Real(number);
        if number == 0.0 && number.is_sign_negative() {
            slots[3] = SqlValue::Integer(1);
        }
    } else {
        bail!("native archive number has no exact scalar representation");
    }
    Ok(())
}

fn cell_text(row: &Row<'_>, name: &str) -> rusqlite::Result<String> {
    let bytes: Vec<u8> = row.get(format!("{name}_utf8").as_str())?;
    String::from_utf8(bytes).map_err(|_| rusqlite::Error::InvalidQuery)
}

fn cell_opt_text(row: &Row<'_>, name: &str) -> rusqlite::Result<Option<String>> {
    let bytes: Option<Vec<u8>> = row.get(format!("{name}_utf8").as_str())?;
    bytes
        .map(|bytes| String::from_utf8(bytes).map_err(|_| rusqlite::Error::InvalidQuery))
        .transpose()
}

fn cell_number(row: &Row<'_>, name: &str) -> rusqlite::Result<Value> {
    if let Some(value) = row.get::<_, Option<i64>>(format!("{name}_signed").as_str())? {
        return Ok(Value::from(value));
    }
    if let Some(value) = row.get::<_, Option<String>>(format!("{name}_unsigned").as_str())? {
        return Ok(Value::from(
            value.parse::<u64>().map_err(|_| rusqlite::Error::InvalidQuery)?,
        ));
    }
    let mut real: f64 = row.get(format!("{name}_real").as_str())?;
    match row.get::<_, Option<i64>>(format!("{name}_negative_zero").as_str())? {
        None => {}
        Some(1) if real == 0.0 => real = -0.0,
        Some(_) => return Err(rusqlite::Error::InvalidQuery),
    }
    serde_json::Number::from_f64(real)
        .map(Value::Number)
        .ok_or(rusqlite::Error::InvalidQuery)
}

fn decode(row: &Row<'_>, column: &ArchiveColumn) -> rusqlite::Result<Option<Value>> {
    let name = column.name;
    let state: i64 = row.get(format!("{name}_state").as_str())?;
    if state == 0 {
        return Ok(None);
    }
    if state == 1 {
        return Ok(Some(Value::Null));
    }
    let decoded = match column.kind {
        K::Text => Value::String(cell_text(row, name)?),
        K::ObjectText if state == 3 => Value::String(cell_text(row, name)?),
        K::ObjectNumber if state == 3 => cell_number(row, name)?,
        K::Object | K::ObjectText | K::ObjectNumber => Value::Object(Map::new()),
        K::Array => Value::Array(Vec::new()),
        K::Bool => Value::Bool(row.get::<_, i64>(format!("{name}_value").as_str())? != 0),
        // Only NumberText owns a string slot. Probing utf8 for a plain
        // Number would read a column that does not exist.
        K::Number => cell_number(row, name)?,
        K::NumberText => match cell_opt_text(row, name)? {
            Some(text) => Value::String(text),
            None => cell_number(row, name)?,
        },
    };
    Ok(Some(decoded))
}

// ============================================================================
// Native relation driver
// ============================================================================

struct StoredRow {
    ordinal: i64,
    positions: Vec<i64>,
    value: Value,
}

fn at<'a>(mut value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    for key in path {
        value = value.get(*key)?;
    }
    Some(value)
}

fn at_mut<'a>(mut value: &'a mut Value, path: &[&str]) -> Option<&'a mut Value> {
    for key in path {
        value = value.as_object_mut()?.get_mut(*key)?;
    }
    Some(value)
}

fn put(value: &mut Value, path: &[&str], item: Value) -> Result<()> {
    if path.is_empty() {
        ensure!(value.is_null(), "native archive scalar was already present");
        *value = item;
        return Ok(());
    }
    if value.is_null() {
        *value = Value::Object(Map::new());
    }
    let object = value
        .as_object_mut()
        .context("native archive column conflicts with a scalar parent")?;
    put(
        object.entry(path[0].to_owned()).or_insert(Value::Null),
        &path[1..],
        item,
    )
}

fn save_native(tx: &Transaction<'_>, command: CommandId, messages: &[Value]) -> Result<()> {
    let messages=messages.iter().map(|message|NativeArchiveMessage::from_wire(message)
        .map(|message|message.to_storage())).collect::<std::result::Result<Vec<_>,_>>()?;
    save_native_storage(tx,command,&messages)
}

fn save_native_storage(tx: &Transaction<'_>, command: CommandId, messages: &[Value]) -> Result<()> {
    let mut groups: Vec<Vec<StoredRow>> = Vec::with_capacity(TABLES.len());
    for table in TABLES {
        let rows = match table.parent {
            Some(parent) => {
                let mut rows = Vec::new();
                for record in &groups[parent] {
                    if let Some(items) = at(&record.value, table.path).and_then(Value::as_array) {
                        for (position, value) in items.iter().enumerate() {
                            let mut positions = record.positions.clone();
                            positions.push(
                                i64::try_from(position)
                                    .context("Native archive collection position exceeds i64")?,
                            );
                            rows.push(StoredRow {
                                ordinal: record.ordinal,
                                positions,
                                value: value.clone(),
                            });
                        }
                    }
                }
                rows
            }
            None => messages
                .iter()
                .enumerate()
                .map(|(ordinal, value)| {
                    Ok(StoredRow {
                        ordinal: i64::try_from(ordinal)
                            .context("Native archive message ordinal exceeds i64")?,
                        positions: Vec::new(),
                        value: value.clone(),
                    })
                })
                .collect::<Result<Vec<_>>>()?,
        };
        groups.push(rows);
    }
    for (table, rows) in TABLES.iter().zip(groups) {
        if rows.is_empty() {
            continue;
        }
        let mut names = vec!["command_id".to_owned(), "message_ordinal".to_owned()];
        if table.parent.is_none() {
            names.push("native_id_present".to_owned());
            names.push("message_id".to_owned());
        }
        names.extend(table.positions.iter().map(|position| (*position).to_owned()));
        for column in table.columns {
            for (suffix, _) in slots(column.kind) {
                names.push(format!("{}_{}", column.name, suffix));
            }
        }
        let placeholders = (1..=names.len())
            .map(|index| format!("?{index}"))
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({placeholders})",
            table.name,
            names
                .iter()
                .map(|name| format!("\"{name}\""))
                .collect::<Vec<_>>()
                .join(",")
        );
        let mut statement = tx.prepare_cached(&sql)?;
        for row in rows {
            let mut values = vec![
                SqlValue::Text(command.to_string()),
                SqlValue::Integer(row.ordinal),
            ];
            if table.parent.is_none() {
                let message_id = row.value.get("id").and_then(Value::as_str);
                values.push(SqlValue::Integer(i64::from(message_id.is_some())));
                values.push(message_id.map_or(SqlValue::Null, |value| {
                    SqlValue::Text(value.to_owned())
                }));
            }
            values.extend(row.positions.into_iter().map(SqlValue::Integer));
            for column in table.columns {
                values.extend(encode(column, at(&row.value, column.path))?);
            }
            statement.execute(rusqlite::params_from_iter(values))?;
        }
    }
    Ok(())
}

fn load_native(db: &Connection, command: CommandId) -> Result<Vec<StoredRow>> {
    load_native_layout(db,command,TABLES)
}
fn load_native_layout(db: &Connection, command: CommandId,tables:&[ArchiveTable]) -> Result<Vec<StoredRow>> {
    let command_text = command.to_string();
    let mut groups: Vec<Vec<StoredRow>> = Vec::with_capacity(TABLES.len());
    for table in tables {
        let mut names = vec!["message_ordinal".to_owned()];
        if table.parent.is_none() {
            names.push("message_id".to_owned());
        }
        names.extend(table.positions.iter().map(|position| (*position).to_owned()));
        for column in table.columns {
            for (suffix, _) in slots(column.kind) {
                names.push(format!("{}_{}", column.name, suffix));
            }
        }
        let order = std::iter::once("message_ordinal")
            .chain(table.positions.iter().copied())
            .collect::<Vec<_>>()
            .join(",");
        let selected = names
            .iter()
            .map(|name| format!("\"{name}\""))
            .collect::<Vec<_>>()
            .join(",");
        let mut statement = db.prepare(&format!(
            "SELECT {selected} FROM {} WHERE command_id=?1 ORDER BY {order}",
            table.name
        ))?;
        let raw = statement
            .query_map([&command_text], |row| {
                let ordinal: i64 = row.get("message_ordinal")?;
                let message_id = if table.parent.is_none() {
                    Some(row.get::<_, String>("message_id")?)
                } else {
                    None
                };
                let mut positions = Vec::with_capacity(table.positions.len());
                for position in table.positions {
                    positions.push(row.get::<_, i64>(*position)?);
                }
                let mut cells = Vec::with_capacity(table.columns.len());
                for column in table.columns {
                    cells.push(decode(row, column)?);
                }
                Ok((ordinal, message_id, positions, cells))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut rows = Vec::with_capacity(raw.len());
        for (ordinal, message_id, positions, cells) in raw {
            // A message is always an object; collection elements may be any
            // scalar and start unset until their single column is decoded.
            let mut value = if table.parent.is_none() {
                Value::Object(Map::new())
            } else {
                Value::Null
            };
            let mut decoded: Vec<(&'static [&'static str], bool)> = Vec::new();
            for (column, item) in table.columns.iter().zip(cells) {
                let parent_present = decoded
                    .iter()
                    .filter(|(path, _)| {
                        path.len() < column.path.len() && column.path.starts_with(path)
                    })
                    .max_by_key(|(path, _)| path.len())
                    .map(|(_, present)| *present);
                match item {
                    Some(item) => {
                        ensure!(
                            parent_present != Some(false),
                            "Command {command}, message {}, native archive column {} has an absent parent; restore the original journal",
                            message_id.as_deref().unwrap_or("<missing id>"),
                            column.path.join(".")
                        );
                        put(&mut value, column.path, item).with_context(|| {
                            format!(
                                "Command {command}, message {}, native archive column {}",
                                message_id.as_deref().unwrap_or("<missing id>"),
                                column.path.join(".")
                            )
                        })?;
                        decoded.push((column.path, true));
                    }
                    None => decoded.push((column.path, false)),
                }
            }
            if let Some(message_id) = message_id {
                bind_message_identity(&mut value, &message_id)
                    .with_context(|| format!("Command {command}"))?;
            }
            rows.push(StoredRow {
                ordinal,
                positions,
                value,
            });
        }
        groups.push(rows);
    }
    for index in (1..tables.len()).rev() {
        let table = &tables[index];
        let parent_index = table
            .parent
            .context("Native archive child table without parent")?;
        let children = std::mem::take(&mut groups[index]);
        let parents = groups[parent_index]
            .iter()
            .enumerate()
            .map(|(index, row)| ((row.ordinal, row.positions.clone()), index))
            .collect::<BTreeMap<_, _>>();
        for child in children {
            let mut positions = child.positions.clone();
            let position = positions
                .pop()
                .context("Native archive child row without position")?;
            let parent = *parents
                .get(&(child.ordinal, positions))
                .with_context(|| {
                    format!(
                        "Command {command}: native archive relation {} row has no parent; restore the original journal",
                        table.name
                    )
                })?;
            let items = at_mut(&mut groups[parent_index][parent].value, table.path)
                .with_context(|| {
                    format!(
                        "Command {command}: native archive relation {} row has no array parent; restore the original journal",
                        table.name
                    )
                })?
                .as_array_mut()
                .context("Native archive relation parent is not an array")?;
            ensure!(
                position == items.len() as i64,
                "Command {command}: native archive relation {} is out of order; restore the original journal",
                table.name
            );
            items.push(child.value);
        }
    }
    let mut messages=std::mem::take(&mut groups[0]);
    for row in &mut messages {
        row.value=NativeArchiveMessage::from_storage(&row.value)?.into_wire();
    }
    Ok(messages)
}

// ============================================================================
// Runner augmentations: attachment snapshots and publication receipts
// ============================================================================

struct StoredFile {
    file: ArchiveFile,
    sha256_state: u8,
    data_state: u8,
}

fn presence(value: Option<&Value>) -> u8 {
    match value {
        None => 0,
        Some(Value::Null) => 1,
        Some(_) => 2,
    }
}

fn stored_files(raw: &Value) -> Result<Vec<StoredFile>> {
    let files: Vec<ArchiveFile> = serde_json::from_value(raw.clone())
        .context("unsupported __yoloforge_files_v1 entry; add a typed attachment adapter")?;
    let array = raw
        .as_array()
        .context("__yoloforge_files_v1 is not an array")?;
    ensure!(
        array.len() == files.len(),
        "__yoloforge_files_v1 length changed while decoding"
    );
    array
        .iter()
        .zip(files)
        .map(|(raw, file)| {
            let raw = raw
                .as_object()
                .context("__yoloforge_files_v1 entry is not an object")?;
            let sha256_state = presence(raw.get("sha256"));
            let data_state = presence(raw.get("data"));
            ensure!(
                (sha256_state == 2) == file.sha256.is_some(),
                "__yoloforge_files_v1 sha256 presence differs"
            );
            ensure!(
                (data_state == 2) == file.data.is_some(),
                "__yoloforge_files_v1 data presence differs"
            );
            Ok(StoredFile {
                file,
                sha256_state,
                data_state,
            })
        })
        .collect()
}

fn save_attachments(
    tx: &Transaction<'_>,
    command: CommandId,
    ordinal: usize,
    files: &[StoredFile],
) -> Result<()> {
    let id = command.to_string();
    let ordinal = ordinal as i64;
    tx.execute(
        "INSERT INTO archive_native_attachments(command_id,message_ordinal,item_count) VALUES(?1,?2,?3)",
        params![id, ordinal, files.len() as i64],
    )?;
    for (position, stored) in files.iter().enumerate() {
        let file = &stored.file;
        tx.execute(
            "INSERT INTO archive_native_attachment_entries(
                command_id,message_ordinal,position,uri,name,mime,status,
                sha256_state,sha256,data_state,data) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                id,
                ordinal,
                position as i64,
                file.uri,
                file.name,
                file.mime,
                file.status,
                stored.sha256_state as i64,
                if stored.sha256_state == 2 { file.sha256.as_deref() } else { None },
                stored.data_state as i64,
                if stored.data_state == 2 { file.data.as_deref() } else { None },
            ],
        )?;
    }
    Ok(())
}

/// Two queries for every attachment of the command, grouped per message in
/// the application. Never one lookup per message.
fn load_attachments(db: &Connection, command: CommandId) -> Result<BTreeMap<i64, Value>> {
    let id = command.to_string();
    let mut header = db.prepare(
        "SELECT message_ordinal,item_count FROM archive_native_attachments
         WHERE command_id=?1 ORDER BY message_ordinal",
    )?;
    let headers = header
        .query_map([&id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut counts = BTreeMap::new();
    for (ordinal, count) in headers {
        ensure!(
            count >= 0,
            "Command {command}, message ordinal {ordinal}: negative attachment count"
        );
        ensure!(
            counts.insert(ordinal, count as usize).is_none(),
            "Command {command}, message ordinal {ordinal}: duplicate attachment header; restore the original journal"
        );
    }
    let mut entries = db.prepare(
        "SELECT message_ordinal,position,uri,name,mime,status,sha256_state,sha256,data_state,data
         FROM archive_native_attachment_entries
         WHERE command_id=?1 ORDER BY message_ordinal,position",
    )?;
    let rows = entries
        .query_map([&id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, i64>(8)?,
                row.get::<_, Option<String>>(9)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut grouped: BTreeMap<i64, Vec<_>> = BTreeMap::new();
    for row in rows {
        grouped.entry(row.0).or_default().push(row);
    }
    let mut out = BTreeMap::new();
    for (ordinal, count) in counts {
        let rows = grouped.remove(&ordinal).unwrap_or_default();
        ensure!(
            rows.len() == count,
            "Command {command}, message ordinal {ordinal}: attachment count differs; restore the original journal"
        );
        let mut files = Vec::with_capacity(rows.len());
        for (_, position, uri, name, mime, status, sha256_state, sha256, data_state, data) in rows {
            ensure!(
                position == files.len() as i64,
                "Command {command}, message ordinal {ordinal}: attachment order gap; restore the original journal"
            );
            let mut entry = Map::new();
            entry.insert("uri".into(), Value::String(uri));
            entry.insert("name".into(), Value::String(name));
            entry.insert("mime".into(), Value::String(mime));
            entry.insert("status".into(), Value::String(status));
            match sha256_state {
                0 => {}
                1 => {
                    entry.insert("sha256".into(), Value::Null);
                }
                2 => {
                    entry.insert(
                        "sha256".into(),
                        Value::String(sha256.context("Attachment sha256 missing")?),
                    );
                }
                other => bail!("Unknown attachment sha256 presence {other}"),
            }
            match data_state {
                0 => {}
                1 => {
                    entry.insert("data".into(), Value::Null);
                }
                2 => {
                    entry.insert(
                        "data".into(),
                        Value::String(data.context("Attachment data missing")?),
                    );
                }
                other => bail!("Unknown attachment data presence {other}"),
            }
            files.push(Value::Object(entry));
        }
        let value = Value::Array(files);
        serde_json::from_value::<Vec<ArchiveFile>>(value.clone()).with_context(|| {
            format!("Command {command}, message ordinal {ordinal}: unsupported stored attachment")
        })?;
        out.insert(ordinal, value);
    }
    ensure!(
        grouped.is_empty(),
        "Command {command}: attachment entries without a header; restore the original journal"
    );
    Ok(out)
}

fn outcome_text(outcome: &PublicationOutcome) -> &'static str {
    match outcome {
        PublicationOutcome::Local => "local",
        PublicationOutcome::Managed => "managed",
        PublicationOutcome::Blocked => "blocked",
        PublicationOutcome::NotPublished => "not_published",
    }
}

fn publication(command: CommandId, message: &Value) -> Result<PublicationNotice> {
    let object = message
        .as_object()
        .context("publication archive is not an object")?;
    ensure!(
        object.len() == 4
            && ["id", "type", "time", "publication"]
                .iter()
                .all(|key| object.contains_key(*key)),
        "publication archive has unexpected fields"
    );
    ensure!(
        object["type"].as_str() == Some(PUBLICATION_ARCHIVE_TYPE),
        "publication archive type differs"
    );
    ensure!(
        object["id"].as_str() == Some(format!("factory_publication_{command}").as_str()),
        "publication archive ID differs from the command"
    );
    let time = object["time"]
        .as_object()
        .context("publication archive time missing")?;
    ensure!(time.len() == 1, "publication archive time has unexpected fields");
    let created = time["created"]
        .as_u64()
        .context("publication archive time.created is not an unsigned integer")?;
    let notice = object["publication"]
        .as_object()
        .context("publication notice missing")?;
    ensure!(
        notice.len() == 2 && notice.contains_key("unix_ms") && notice.contains_key("outcome"),
        "publication notice has unexpected fields"
    );
    let unix_ms = notice["unix_ms"]
        .as_u64()
        .context("publication unix_ms is not an unsigned integer")?;
    ensure!(
        unix_ms == created,
        "publication unix_ms differs from its time.created"
    );
    let outcome = match notice["outcome"]
        .as_str()
        .context("publication outcome missing")?
    {
        "local" => PublicationOutcome::Local,
        "managed" => PublicationOutcome::Managed,
        "blocked" => PublicationOutcome::Blocked,
        "not_published" => PublicationOutcome::NotPublished,
        other => bail!("unknown publication outcome {other}"),
    };
    Ok(PublicationNotice { unix_ms, outcome })
}

fn save_publication(
    tx: &Transaction<'_>,
    command: CommandId,
    ordinal: usize,
    notice: &PublicationNotice,
) -> Result<()> {
    tx.execute(
        "INSERT INTO archive_native_publication(command_id,message_ordinal,unix_ms,outcome)
         VALUES(?1,?2,?3,?4)",
        params![
            command.to_string(),
            ordinal as i64,
            exact(notice.unix_ms),
            outcome_text(&notice.outcome),
        ],
    )?;
    Ok(())
}

/// One query for every publication receipt of the command.
fn load_publications(
    db: &Connection,
    command: CommandId,
) -> Result<BTreeMap<i64, PublicationNotice>> {
    let mut statement = db.prepare(
        "SELECT message_ordinal,unix_ms,outcome FROM archive_native_publication
         WHERE command_id=?1 ORDER BY message_ordinal",
    )?;
    let rows = statement
        .query_map([command.to_string()], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = BTreeMap::new();
    for (ordinal, unix_ms, outcome) in rows {
        let outcome = match outcome.as_str() {
            "local" => PublicationOutcome::Local,
            "managed" => PublicationOutcome::Managed,
            "blocked" => PublicationOutcome::Blocked,
            "not_published" => PublicationOutcome::NotPublished,
            other => bail!("Command {command}: unknown stored publication outcome {other}"),
        };
        ensure!(
            out.insert(
                ordinal,
                PublicationNotice {
                    unix_ms: parse_u64(&unix_ms, "publication time")?,
                    outcome,
                }
            )
            .is_none(),
            "Command {command}: duplicate publication receipt; restore the original journal"
        );
    }
    Ok(out)
}

// ============================================================================
// Cursor, outbox and blobs
// ============================================================================

fn load_cursor_row(db: &Connection, id: CommandId) -> Result<Option<Cursor>> {
    type Raw = (
        i64,
        i64,
        String,
        String,
        i64,
        String,
        String,
        Option<String>,
        i64,
        i64,
        i64,
    );
    let raw: Option<Raw> = db
        .query_row(
            "SELECT native_archived,supplement_scan_complete,supplement_after,retry_after_ms,
                backfill_failures,backfill_error,revision,\"next\",final_scan,
                native_final_page_queued,finished
             FROM archive_cursors WHERE command_id=?1",
            [id.to_string()],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                    row.get(9)?,
                    row.get(10)?,
                ))
            },
        )
        .optional()?;
    let Some((
        native_archived,
        supplement_scan_complete,
        supplement_after,
        retry_after_ms,
        backfill_failures,
        backfill_error,
        revision,
        next,
        final_scan,
        native_final_page_queued,
        finished,
    )) = raw
    else {
        return Ok(None);
    };
    Ok(Some(Cursor {
        native_archived: native_archived != 0,
        blobs: Vec::new(),
        supplement_scan_complete: supplement_scan_complete != 0,
        supplement_after: parse_u64(&supplement_after, "supplement cursor")?,
        retry_after_ms: parse_u64(&retry_after_ms, "archive retry time")?,
        backfill_failures: u8::try_from(backfill_failures)
            .context("Archive backfill failure count out of range")?,
        backfill_error,
        revision: parse_u64(&revision, "archive revision")?,
        next,
        final_scan: final_scan != 0,
        native_final_page_queued: native_final_page_queued != 0,
        finished: finished != 0,
        pending: None,
    }))
}

fn load_blobs(db: &Connection, id: CommandId) -> Result<Vec<Pending>> {
    let mut statement = db.prepare(
        "SELECT position,sha256,bytes,uri,name,mime,message_id,source_revision,
            captured_ms,received,spool_path
         FROM archive_blobs WHERE command_id=?1 ORDER BY position",
    )?;
    let rows = statement
        .query_map([id.to_string()], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
                row.get::<_, String>(10)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut blobs = Vec::with_capacity(rows.len());
    for (
        position,
        sha256,
        bytes,
        uri,
        name,
        mime,
        message_id,
        source_revision,
        captured_ms,
        received,
        spool_path,
    ) in rows
    {
        ensure!(
            position == blobs.len() as i64,
            "Command {id}: archive blob order gap; restore the original journal"
        );
        let blob = Pending {
            file: ArchiveBlob {
                sha256,
                bytes: parse_u64(&bytes, "archive blob size")?,
                uri,
                name,
                mime,
                message_id,
                source_revision: parse_u64(&source_revision, "archive blob source revision")?,
                captured_unix_ms: parse_u64(&captured_ms, "archive blob capture time")?,
            },
            offset: parse_u64(&received, "archive blob progress")?,
            path: spool_path.into(),
        };
        ensure!(
            blob.offset <= blob.file.bytes,
            "Command {id}: archive blob progress exceeds its size; restore the original journal"
        );
        blobs.push(blob);
    }
    Ok(blobs)
}

fn load_batch(db: &Connection, id: CommandId) -> Result<Option<ArchiveBatch>> {
    type Raw = (
        i64,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<i64>,
    );
    let raw: Option<Raw> = db
        .query_row(
            "SELECT batch_present,session_id,revision,captured_ms,final_scan_complete
             FROM archive_outbox WHERE command_id=?1",
            [id.to_string()],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let present = raw.as_ref().is_some_and(|row| row.0 != 0);
    if !present {
        let orphan: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM archive_native WHERE command_id=?1)",
            [id.to_string()],
            |row| row.get(0),
        )?;
        ensure!(
            !orphan,
            "Command {id}: native archive messages without an outbox batch; restore the original journal"
        );
        return Ok(None);
    }
    let (_, session_id, revision, captured_ms, final_scan_complete) =
        raw.context("Outbox batch header disappeared")?;
    let (session_id, revision, captured_ms, final_scan_complete) = (
        session_id.context("Outbox session missing")?,
        revision.context("Outbox revision missing")?,
        captured_ms.context("Outbox capture time missing")?,
        final_scan_complete.context("Outbox final scan state missing")?,
    );
    // Every relation is read once for the whole command and grouped per
    // message here; nothing below issues a per-message query.
    let native = load_native(db, id)?;
    let mut attachments = load_attachments(db, id)?;
    let mut publications = load_publications(db, id)?;
    let mut messages = Vec::with_capacity(native.len());
    for (index, row) in native.into_iter().enumerate() {
        ensure!(
            row.ordinal == index as i64,
            "Command {id}: native archive message order gap at ordinal {}; restore the original journal",
            row.ordinal
        );
        let mut message = row.value;
        let identity = message
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("#{index}"));
        let publication_receipt = publications.remove(&row.ordinal);
        let attachments = attachments.remove(&row.ordinal);
        let is_publication =
            message.get("type").and_then(Value::as_str) == Some(PUBLICATION_ARCHIVE_TYPE);
        match publication_receipt {
            Some(notice) => {
                ensure!(
                    is_publication,
                    "Command {id}, message {identity}: publication receipt attached to a native message; restore the original journal"
                );
                message
                    .as_object_mut()
                    .context("Native archive message is not an object")?
                    .insert("publication".into(), serde_json::to_value(&notice)?);
                publication(id, &message).map_err(|error| {
                    anyhow!(
                        "Command {id}, message {identity}: {error}; restore the original journal"
                    )
                })?;
            }
            None => {
                ensure!(
                    !is_publication,
                    "Command {id}, message {identity}: publication receipt missing; restore the original journal"
                );
                NativeArchiveMessage::from_wire(&message).map_err(|error| {
                    anyhow!(
                        "Command {id}, message {identity}: {error}; restore the original journal"
                    )
                })?;
            }
        }
        if let Some(files) = attachments {
            message
                .as_object_mut()
                .context("Native archive message is not an object")?
                .insert(ARCHIVE_FILES_KEY.into(), files);
        }
        messages.push(message);
    }
    ensure!(
        attachments.is_empty() && publications.is_empty(),
        "Command {id}: archive augmentation without a message; restore the original journal"
    );
    Ok(Some(ArchiveBatch {
        session_id,
        revision: parse_u64(&revision, "outbox revision")?,
        captured_unix_ms: parse_u64(&captured_ms, "outbox capture time")?,
        final_scan_complete: final_scan_complete != 0,
        messages,
    }))
}

pub(super) fn load(db: &Connection, id: CommandId) -> Result<Cursor> {
    let Some(mut cursor) = load_cursor_row(db, id)? else {
        return Ok(Cursor::default());
    };
    cursor.blobs = load_blobs(db, id)?;
    cursor.pending = load_batch(db, id)?;
    Ok(cursor)
}

fn save_cursor(tx: &Transaction<'_>, record: &Record) -> Result<()> {
    let cursor = &record.archive;
    tx.execute(
        "INSERT INTO archive_cursors(
            command_id,native_archived,supplement_scan_complete,supplement_after,
            retry_after_ms,backfill_failures,backfill_error,revision,\"next\",
            final_scan,native_final_page_queued,finished)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)
         ON CONFLICT(command_id) DO UPDATE SET
            native_archived=excluded.native_archived,
            supplement_scan_complete=excluded.supplement_scan_complete,
            supplement_after=excluded.supplement_after,
            retry_after_ms=excluded.retry_after_ms,
            backfill_failures=excluded.backfill_failures,
            backfill_error=excluded.backfill_error,
            revision=excluded.revision,
            \"next\"=excluded.\"next\",
            final_scan=excluded.final_scan,
            native_final_page_queued=excluded.native_final_page_queued,
            finished=excluded.finished",
        params![
            record.command.id.to_string(),
            i64::from(cursor.native_archived),
            i64::from(cursor.supplement_scan_complete),
            exact(cursor.supplement_after),
            ordered(cursor.retry_after_ms),
            i64::from(cursor.backfill_failures),
            cursor.backfill_error,
            exact(cursor.revision),
            cursor.next,
            i64::from(cursor.final_scan),
            i64::from(cursor.native_final_page_queued),
            i64::from(cursor.finished),
        ],
    )?;
    Ok(())
}

/// Wire equality is stricter than Value's numeric equality: -0.0 and +0.0
/// are distinct immutable evidence. Serialization here is memory-only.
fn same_batch(left: &ArchiveBatch, right: &ArchiveBatch) -> Result<bool> {
    Ok(serde_json::to_vec(left)? == serde_json::to_vec(right)?)
}

fn guard(record: &Record, previous: &Cursor) -> Result<()> {
    if record.inputs_purged {
        return Ok(());
    }
    let id = record.command.id;
    if let Some(old) = &previous.pending {
        match &record.archive.pending {
            Some(new) if same_batch(new, old)? => {}
            Some(new) => {
                ensure!(
                    record.archive.revision >= old.revision,
                    "Command {id}: pending archive revision {} has no Factory receipt before revision {}; restore the original journal",
                    old.revision,
                    new.revision
                );
                ensure!(
                    new.revision > old.revision,
                    "Command {id}: pending archive revision {} was replaced without advancing; restore the original journal",
                    old.revision
                );
            }
            None => ensure!(
                record.archive.revision >= old.revision,
                "Command {id}: pending archive revision {} cannot be discarded before its Factory receipt; restore the original journal",
                old.revision
            ),
        }
    }
    ensure!(
        record.archive.blobs.len() >= previous.blobs.len(),
        "Command {id}: archive blobs cannot be removed; restore the original journal"
    );
    for (position, (old, new)) in previous
        .blobs
        .iter()
        .zip(&record.archive.blobs)
        .enumerate()
    {
        ensure!(
            old.file == new.file && old.path == new.path,
            "Command {id}: archive blob {position} identity changed; restore the original journal"
        );
        ensure!(
            new.offset >= old.offset && new.offset <= new.file.bytes,
            "Command {id}: archive blob {position} progress moved backwards; restore the original journal"
        );
    }
    Ok(())
}

fn save_outbox(tx: &Transaction<'_>, record: &Record, previous: &Cursor) -> Result<()> {
    let id = record.command.id;
    let batch = if record.inputs_purged {
        None
    } else {
        record.archive.pending.as_ref()
    };
    let changed = record.inputs_purged
        || match (&previous.pending, batch) {
            (Some(old), Some(new)) => !same_batch(old, new)?,
            (None, None) => false,
            _ => true,
        };
    // Every save writes this slot, including the empty one. The outbox relation
    // therefore participates in the same atomic commit as the command header,
    // and a failed detail write never leaves a partially advanced cursor.
    let (session, revision, captured, final_scan) = match batch {
        Some(batch) => (
            Some(batch.session_id.as_str()),
            Some(exact(batch.revision)),
            Some(exact(batch.captured_unix_ms)),
            Some(i64::from(batch.final_scan_complete)),
        ),
        None => (None, None, None, None),
    };
    tx.execute(
        "INSERT INTO archive_outbox(
            command_id,batch_present,session_id,revision,captured_ms,final_scan_complete)
         VALUES(?1,?2,?3,?4,?5,?6)
         ON CONFLICT(command_id) DO UPDATE SET
            batch_present=excluded.batch_present,session_id=excluded.session_id,
            revision=excluded.revision,captured_ms=excluded.captured_ms,
            final_scan_complete=excluded.final_scan_complete",
        params![
            id.to_string(),
            i64::from(batch.is_some()),
            session,
            revision,
            captured,
            final_scan,
        ],
    )?;
    if !changed {
        return Ok(());
    }
    tx.execute(
        "DELETE FROM archive_native WHERE command_id=?1",
        [id.to_string()],
    )?;
    let Some(batch) = batch else {
        return Ok(());
    };
    let mut native = Vec::with_capacity(batch.messages.len());
    let mut files = Vec::with_capacity(batch.messages.len());
    let mut publications = Vec::with_capacity(batch.messages.len());
    for (ordinal, message) in batch.messages.iter().enumerate() {
        let identity = message
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("#{ordinal}"));
        let unsupported = |error: &dyn std::fmt::Display| {
            anyhow!(
                "Command {id}, message {identity}: {error}; original retained by rollback"
            )
        };
        let mut value = message.clone();
        let object = value
            .as_object_mut()
            .ok_or_else(|| unsupported(&"native archive message is not an object"))?;
        let stored = match object.remove(ARCHIVE_FILES_KEY) {
            None => None,
            Some(raw) => Some(stored_files(&raw).map_err(|error| unsupported(&error))?),
        };
        let is_publication =
            object.get("type").and_then(Value::as_str) == Some(PUBLICATION_ARCHIVE_TYPE);
        let notice = if is_publication {
            Some(publication(id, &value).map_err(|error| unsupported(&error))?)
        } else {
            ensure!(
                object.get("publication").is_none(),
                "native archive message has an unknown publication field"
            );
            NativeArchiveMessage::from_wire(&value).map_err(|error| {
                let context = unsupported(&error).to_string();
                anyhow::Error::new(error).context(context)
            })?;
            None
        };
        native.push(value);
        files.push(stored);
        publications.push(notice);
    }
    save_native(tx, id, &native)?;
    for (ordinal, (files, notice)) in files.into_iter().zip(publications).enumerate() {
        if let Some(files) = files {
            save_attachments(tx, id, ordinal, &files)?;
        }
        if let Some(notice) = notice {
            save_publication(tx, id, ordinal, &notice)?;
        }
    }
    Ok(())
}

fn save_blobs(tx: &Transaction<'_>, record: &Record, previous: &Cursor) -> Result<()> {
    let id = record.command.id;
    let id_text = id.to_string();
    if record.inputs_purged {
        tx.execute("DELETE FROM archive_blobs WHERE command_id=?1", [&id_text])?;
        return Ok(());
    }
    for (position, pending) in record.archive.blobs.iter().enumerate() {
        if position < previous.blobs.len() {
            if previous.blobs[position].offset != pending.offset {
                let changed = tx.execute(
                    "UPDATE archive_blobs SET received=?3 WHERE command_id=?1 AND position=?2",
                    params![id_text, position as i64, ordered(pending.offset)],
                )?;
                ensure!(
                    changed == 1,
                    "Command {id}: archive blob {position} disappeared during save"
                );
            }
            continue;
        }
        let file = &pending.file;
        tx.execute(
            "INSERT INTO archive_blobs(
                command_id,position,sha256,bytes,uri,name,mime,message_id,
                source_revision,captured_ms,received,spool_path)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![
                id_text,
                position as i64,
                file.sha256,
                ordered(file.bytes),
                file.uri,
                file.name,
                file.mime,
                file.message_id,
                exact(file.source_revision),
                exact(file.captured_unix_ms),
                ordered(pending.offset),
                pending.path.to_str().context("Non-UTF8 archive spool path")?,
            ],
        )?;
    }
    Ok(())
}

// Only root rows carry an outbox message identity. Child IDs are independent
// native originals and must never be compared with the root identity.
fn bind_message_identity(value: &mut Value, message_id: &str) -> Result<()> {
    match value.get("id") {
        Some(existing) => ensure!(
            existing.as_str() == Some(message_id),
            "Message {message_id}: native ID column differs from the outbox identity; restore the original journal"
        ),
        None => {
            value.as_object_mut().context("Native archive message is not an object")?
                .insert("id".into(), Value::String(message_id.into()));
        }
    }
    Ok(())
}

pub(super) fn save(tx: &Transaction<'_>, record: &Record) -> Result<()> {
    let id = record.command.id;
    let previous = load(tx, id)?;
    guard(record, &previous)?;
    save_cursor(tx, record)?;
    save_outbox(tx, record, &previous)?;
    save_blobs(tx, record, &previous)?;
    Ok(())
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);")
            .unwrap();
        db.execute_batch(DDL).unwrap();
        db
    }

    fn record(id: CommandId) -> Record {
        serde_json::from_value(json!({
            "command": {"id": id, "stream_id": StreamId::new(), "runner_id": RunnerId::new(),
                "ownership_epoch": 1, "kind": "run_agent", "state": "accepted",
                "created_unix_ms": 1},
            "ack_request": RequestId::new(), "result_request": RequestId::new(),
            "result": null, "reported": false
        }))
        .unwrap()
    }

    fn insert_command(db: &Connection, id: CommandId) {
        db.execute("INSERT INTO commands(id) VALUES(?1)", [id.to_string()])
            .unwrap();
    }

    fn native_message(id: &str) -> Value {
        json!({
            "id": id,
            "sessionID": "ses\u{0}id",
            "type": "assistant",
            "time": {"created": -0.0, "completed": u64::MAX, "streamed": 1.5},
            "text": "nul\u{0}text",
            "metadata": {},
            "previous": "legacy scalar",
            "model": {"id": "model\u{0}id", "providerID": "provider"},
            "content": [
                {"type": "text", "text": "hello\u{0}world"},
                {"type": "tool", "name": "read", "state": {
                    "status": "streaming",
                    "input": {"filePath": "a\u{0}b", "offset": u64::MAX, "limit": -1}
                }},
                {"type": "tool", "name": "question", "state": {"input": {"questions": [
                    {"header": "h", "question": "q", "multiple": true, "custom": false,
                     "options": [{"label": "l", "description": "d"}]}
                ]}}},
                {"type": "tool", "name": "read", "state": {"input": "{\"raw\":true}"}}
            ],
            "files": [],
            "exit": "Infinity"
        })
    }

    #[test]
    fn search_provider_upgrade_preserves_existing_archives_and_complete_results() {
        let mut db=Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);").unwrap();
        let old_ddl=DDL.lines().filter(|line|!line.contains("state_metadata_provider_")).collect::<Vec<_>>().join("\n");
        db.execute_batch(&old_ddl).unwrap();
        let id=CommandId::new();insert_command(&db,id);
        let tx=db.transaction().unwrap();save(&tx,&record(id)).unwrap();tx.commit().unwrap();
        db.execute("INSERT INTO archive_native(command_id,message_ordinal,native_id_present,message_id)
            VALUES(?1,0,1,'existing')",[id.to_string()]).unwrap();
        let tx=db.transaction().unwrap();
        migrate_search_provider(&tx).unwrap();migrate_search_provider(&tx).unwrap();
        assert_eq!(tx.query_row("SELECT message_id FROM archive_native",[],|r|r.get::<_,String>(0)).unwrap(),"existing");
        tx.commit().unwrap();
        let id=CommandId::new();insert_command(&db,id);
        let mut original=record(id);let mut messages=Vec::new();
        for collection in ["content","parts"] {
            for metadata in [json!({"truncated":false}),json!({"provider":null}),json!({"provider":""}),
                json!({"provider":"parallel","truncated":false}),json!({"provider":"exa\u{0}界"})] {
                messages.push(json!({"id":format!("msg_search_{}",messages.len()),"type":"assistant",
                    (collection):[{"type":"tool","id":"search","name":"websearch",
                        "state":{"status":"completed","input":{"query":"Claude auth"},
                            "content":[{"type":"text","text":"Full search result\nhttps://example.invalid/docs\n\u{0}界"}],
                            "metadata":metadata}}]}));
            }
        }
        original.archive.pending=Some(ArchiveBatch {session_id:"ses".into(),revision:1,captured_unix_ms:1,
            final_scan_complete:true,messages});
        let tx=db.transaction().unwrap();save(&tx,&original).unwrap();tx.commit().unwrap();
        assert_eq!(serde_json::to_vec(&load(&db,id).unwrap().pending).unwrap(),
            serde_json::to_vec(&original.archive.pending).unwrap());
        assert!(db.execute("UPDATE archive_native_content SET state_metadata_provider_state=2,state_metadata_provider_utf8=NULL",[]).is_err());
    }

    #[test]
    fn tool_namespace_upgrade_preserves_existing_archives_and_exact_values() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);").unwrap();
        let old_ddl = DDL.lines().filter(|line| !line.contains("input_namespace_")).collect::<Vec<_>>().join("\n");
        db.execute_batch(&old_ddl).unwrap();
        let id = CommandId::new();
        insert_command(&db, id);
        let tx = db.transaction().unwrap();
        save(&tx, &record(id)).unwrap();
        tx.commit().unwrap();
        db.execute("INSERT INTO archive_native(command_id,message_ordinal,native_id_present,message_id)
                    VALUES(?1,0,1,'existing')", [id.to_string()]).unwrap();
        let tx = db.transaction().unwrap();
        migrate_tool_namespace(&tx).unwrap();
        migrate_tool_namespace(&tx).unwrap();
        assert_eq!(tx.query_row("SELECT message_id FROM archive_native", [], |r| r.get::<_,String>(0)).unwrap(), "existing");
        tx.commit().unwrap();

        let id = CommandId::new();
        insert_command(&db, id);
        let mut original = record(id);
        let mut messages = Vec::new();
        for collection in ["content", "parts"] {
            for input in [json!({}), json!({"namespace":null}), json!({"namespace":""}), json!({"namespace":"opencode\u{0}界"})] {
                messages.push(json!({"id":format!("msg_{}", messages.len()),(collection):[
                    {"type":"tool","name":"execute","state":{"status":"completed","input":{"code":"fixture"},
                        "metadata":{"toolCalls":[{"tool":"search","status":"completed","input":input}]}}}
                ]}));
            }
        }
        original.archive.pending = Some(ArchiveBatch {
            session_id:"ses".into(), revision:1, captured_unix_ms:1, final_scan_complete:false, messages,
        });
        let tx = db.transaction().unwrap();
        save(&tx, &original).unwrap();
        tx.commit().unwrap();
        let restored = load(&db, id).unwrap();
        assert_eq!(serde_json::to_vec(&restored.pending).unwrap(), serde_json::to_vec(&original.archive.pending).unwrap());
        // Existing archives used the typed namespace relation. Keep that read
        // path and its constraints covered, although new tool writes are open.
        let tx=db.transaction().unwrap();
        tx.execute("DELETE FROM archive_native WHERE command_id=?1",[id.to_string()]).unwrap();
        save_native_storage(&tx,id,&original.archive.pending.as_ref().unwrap().messages).unwrap();
        tx.commit().unwrap();
        assert_eq!(serde_json::to_vec(&load(&db,id).unwrap().pending).unwrap(),
            serde_json::to_vec(&original.archive.pending).unwrap());
        assert!(db.execute("UPDATE archive_native_content_state_metadata_tool_calls SET input_namespace_state=2,input_namespace_utf8=NULL", []).is_err());
    }

    #[test]
    fn generic_tool_payload_upgrade_keeps_legacy_rows_and_persists_unregistered_tools() {
        let dir=tempfile::tempdir().unwrap();
        let path=dir.path().join("archive.db");
        let mut db=Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);").unwrap();
        let mut old_lines=vec![];
        let mut skipping=false;
        for line in DDL.lines() {
            if line.starts_with("CREATE TABLE archive_native_content_tool_payload ")
                || line.starts_with("CREATE TABLE archive_native_parts_tool_payload ") {skipping=true;}
            if skipping {
                if line==");" {skipping=false;}
            } else if !line.contains("tool_payload") {old_lines.push(line);}
        }
        db.execute_batch(&old_lines.join("\n")).unwrap();
        let legacy=CommandId::new();
        insert_command(&db,legacy);
        let tx=db.transaction().unwrap();
        save(&tx,&record(legacy)).unwrap();
        tx.commit().unwrap();
        db.execute("INSERT INTO archive_native(command_id,message_ordinal,native_id_present,message_id,content_state)
            VALUES(?1,0,1,'legacy',2)",[legacy.to_string()]).unwrap();
        db.execute("INSERT INTO archive_native_content(command_id,message_ordinal,position_0,
            type_state,type_utf8,name_state,name_utf8,state_state,state_input_state,state_input_path_state,state_input_path_utf8)
            VALUES(?1,0,0,2,?2,2,?3,2,2,2,?4)",
            params![legacy.to_string(),b"tool".as_slice(),b"read".as_slice(),b"legacy".as_slice()]).unwrap();
        let tx=db.transaction().unwrap();
        migrate_tool_payload(&tx).unwrap();
        migrate_tool_payload(&tx).unwrap();
        tx.commit().unwrap();
        let old_expected=json!({"id":"legacy","content":[{"type":"tool","name":"read",
            "state":{"input":{"path":"legacy"}}}]});
        assert!(factory_core::native_value_exact_eq(&load_native(&db,legacy).unwrap()[0].value,&old_expected));

        let id=CommandId::new();
        insert_command(&db,id);
        let mut original=record(id);
        let message=json!({"id":"new_mcp","type":"assistant","content":[{
            "type":"tool","name":"mcp_never_registered_before",
            "state":{"status":"completed","input":{"unseen":[null,{},[],false,
                {"nested":["\u{0}界",u64::MAX,i64::MIN,-0.0,0.0]}]},
                "structuredContent":{"new":{"fields":[{"anything":true}]}},
                "metadata":{"arbitrary":["provider-specific",null]}}
        }]});
        original.archive.pending=Some(ArchiveBatch {session_id:"ses_generic".into(),revision:1,captured_unix_ms:1,
            final_scan_complete:true,messages:vec![message.clone()]});
        let tx=db.transaction().unwrap();
        save(&tx,&original).unwrap();
        tx.commit().unwrap();
        let count:i64=db.query_row("SELECT COUNT(*) FROM archive_native_content_tool_payload
            WHERE command_id=?1",[id.to_string()],|r|r.get(0)).unwrap();
        assert!(count>20);
        let legacy_state:i64=db.query_row("SELECT state_state FROM archive_native_content
            WHERE command_id=?1",[id.to_string()],|r|r.get(0)).unwrap();
        assert_eq!(legacy_state,0,"new tool values must not also be stored in legacy columns");
        assert!(db.execute("UPDATE archive_native_content_tool_payload SET parent_signed=position_1
            WHERE command_id=?1 AND parent_state=2",[id.to_string()]).is_err());
        drop(db);
        let db=Connection::open(&path).unwrap();
        assert!(factory_core::native_value_exact_eq(&load(&db,id).unwrap().pending.unwrap().messages[0],&message));
        assert!(factory_core::native_value_exact_eq(&load_native(&db,legacy).unwrap()[0].value,&old_expected));
    }

    #[test]
    fn execute_x_upgrade_preserves_existing_history_and_argument_shapes() {
        let mut db=Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);").unwrap();
        let old_ddl=DDL.lines().filter(|line|!line.contains("input_x_") && !line.contains("state_metadata_error_"))
            .collect::<Vec<_>>().join("\n");
        db.execute_batch(&old_ddl).unwrap();
        let id=CommandId::new();
        insert_command(&db,id);
        let tx=db.transaction().unwrap();
        save(&tx,&record(id)).unwrap();
        tx.commit().unwrap();
        db.execute("INSERT INTO archive_native(command_id,message_ordinal,native_id_present,message_id)
            VALUES(?1,0,1,'original')",[id.to_string()]).unwrap();
        let tx=db.transaction().unwrap();
        migrate_execute_x(&tx).unwrap();
        migrate_execute_x(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(db.query_row("SELECT message_id FROM archive_native",[],|row|row.get::<_,String>(0)).unwrap(),"original");
        let next=CommandId::new();
        insert_command(&db,next);
        let mut record=record(next);
        let mut messages=vec![];
        for collection in ["content","parts"] {
            for input in [json!({"code":"return 1"}),json!({"code":"return 1","x":null}),
                json!({"code":"return 1","x":""}),json!({"code":"return 1","x":"original\u{0}界"})] {
                messages.push(json!({"id":format!("msg_{}",messages.len()),"type":"assistant",
                    (collection):[{"type":"tool","name":"execute","state":{"status":"completed",
                        "input":input,"metadata":{"error":true,"toolCalls":[],"truncated":false},
                        "content":[{"type":"text","text":"retained tool output"}]}}]}));
            }
        }
        record.archive.pending=Some(ArchiveBatch {session_id:"ses_execute".into(),revision:1,captured_unix_ms:1,
            final_scan_complete:true,messages});
        let tx=db.transaction().unwrap();
        save(&tx,&record).unwrap();
        tx.commit().unwrap();
        assert!(factory_core::native_value_exact_eq(
            &serde_json::to_value(load(&db,next).unwrap().pending).unwrap(),
            &serde_json::to_value(record.archive.pending).unwrap()));
    }

    #[test]
    fn openart_upgrade_is_additive_idempotent_and_preserves_existing_messages() {
        let mut db=Connection::open_in_memory().unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);").unwrap();
        let fields=["state_input_mode_","input_mode_","state_input_history_id_","input_history_id_",
            "state_input_timeout_seconds_","input_timeout_seconds_","state_input_params_","input_params_"];
        let old_ddl=DDL.lines().filter(|line|!fields.iter().any(|field|line.contains(field)))
            .collect::<Vec<_>>().join("\n");
        db.execute_batch(&old_ddl).unwrap();
        let id=CommandId::new();
        insert_command(&db,id);
        let tx=db.transaction().unwrap();
        save(&tx,&record(id)).unwrap();
        tx.commit().unwrap();
        db.execute("INSERT INTO archive_native(command_id,message_ordinal,native_id_present,message_id)
            VALUES(?1,0,1,'original')",[id.to_string()]).unwrap();
        let tx=db.transaction().unwrap();
        migrate_openart(&tx).unwrap();
        migrate_openart(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(db.query_row("SELECT message_id FROM archive_native",[],|row|row.get::<_,String>(0)).unwrap(),"original");
        let columns:i64=db.query_row("SELECT COUNT(*) FROM pragma_table_info('archive_native_content')
            WHERE name IN ('state_input_mode_state','state_input_params_prompt_utf8',
                'state_input_history_id_utf8','state_input_timeout_seconds_unsigned')",[],|row|row.get(0)).unwrap();
        assert_eq!(columns,4);
    }

    #[test]
    fn grep_ignore_case_upgrade_preserves_absent_null_false_true_and_existing_messages() {
        let dir=tempfile::tempdir().unwrap();
        let path=dir.path().join("archive.db");
        let mut db=Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);").unwrap();
        let old_ddl=DDL.lines().filter(|line|!line.contains("ignore_case")).collect::<Vec<_>>().join("\n");
        db.execute_batch(&old_ddl).unwrap();
        let existing=CommandId::new();
        insert_command(&db,existing);
        let tx=db.transaction().unwrap();
        save(&tx,&record(existing)).unwrap();
        tx.commit().unwrap();
        db.execute("INSERT INTO archive_native(command_id,message_ordinal,native_id_present,message_id)
            VALUES(?1,0,1,'original')",[existing.to_string()]).unwrap();
        let tx=db.transaction().unwrap();
        migrate_grep_ignore_case(&tx).unwrap();
        migrate_grep_ignore_case(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(db.query_row("SELECT message_id FROM archive_native",[],|r|r.get::<_,String>(0)).unwrap(),"original");
        let id=CommandId::new();
        insert_command(&db,id);
        let mut original=record(id);
        let mut messages=Vec::new();
        for collection in ["content","parts"] {
            for nested in [false,true] {
                for input in [json!({"pattern":"fixture"}),json!({"pattern":"fixture","ignoreCase":null}),
                    json!({"pattern":"fixture","ignoreCase":false}),json!({"pattern":"fixture","ignoreCase":true})] {
                    let part=if nested {json!({"type":"tool","name":"grep","state":{"status":"completed","input":input}})}
                        else {json!({"type":"tool","name":"grep","input":input})};
                    messages.push(json!({"id":format!("msg_{}",messages.len()),"type":"assistant",(collection):[part]}));
                }
            }
        }
        original.archive.pending=Some(ArchiveBatch {session_id:"ses".into(),revision:1,captured_unix_ms:1,
            final_scan_complete:true,messages});
        let tx=db.transaction().unwrap();
        save(&tx,&original).unwrap();
        tx.commit().unwrap();
        drop(db);
        let db=Connection::open(&path).unwrap();
        assert_eq!(serde_json::to_vec(&load(&db,id).unwrap().pending).unwrap(),
            serde_json::to_vec(&original.archive.pending).unwrap());
        assert!(db.execute("UPDATE archive_native_content SET state_input_ignore_case_state=2,
            state_input_ignore_case_value=NULL WHERE command_id=?1",[id.to_string()]).is_err());
    }

    #[test]
    fn shell_max_upgrade_retains_existing_messages_and_roundtrips_all_slots() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("archive.db");
        let mut db = Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);").unwrap();
        let old_ddl = DDL.lines().filter(|line| !line.contains("_max_")).collect::<Vec<_>>().join("\n");
        db.execute_batch(&old_ddl).unwrap();
        let id = CommandId::new();
        insert_command(&db, id);
        // A pre-upgrade message must survive the additive migration.
        let tx = db.transaction().unwrap();
        save(&tx, &record(id)).unwrap();
        tx.commit().unwrap();
        db.execute("UPDATE archive_outbox SET batch_present=1,session_id='ses',
                    revision='1',captured_ms='1',final_scan_complete=0 WHERE command_id=?1",
                    [id.to_string()]).unwrap();
        db.execute("INSERT INTO archive_native(command_id,message_ordinal,native_id_present,message_id)
                    VALUES(?1,0,1,'existing')", [id.to_string()]).unwrap();
        let tx = db.transaction().unwrap();
        migrate_shell_max(&tx).unwrap();
        migrate_shell_max(&tx).unwrap();
        assert_eq!(tx.query_row("SELECT message_id FROM archive_native", [], |r| r.get::<_,String>(0)).unwrap(),"existing");
        tx.commit().unwrap();
        let id = CommandId::new();
        insert_command(&db, id);
        let mut original = record(id);
        let mut messages = Vec::new();
        for collection in ["content","parts"] {
            for nested in [false,true] {
                for max in [json!(4096),json!(u64::MAX),json!(-0.0),Value::Null] {
                    let input = json!({"command":"printf test","max":max});
                    let part = if nested {
                        json!({"type":"tool","name":"shell","state":{"status":"completed","input":input}})
                    } else {json!({"type":"tool","name":"shell","input":input})};
                    messages.push(json!({"id":format!("msg_{}",messages.len()),(collection):[part]}));
                }
            }
        }
        original.archive.pending = Some(ArchiveBatch {
            session_id:"ses".into(), revision:1, captured_unix_ms:1,
            final_scan_complete:false, messages,
        });
        let tx = db.transaction().unwrap();
        save(&tx, &original).unwrap();
        tx.commit().unwrap();
        drop(db);
        let db = Connection::open(&path).unwrap();
        let restored = load(&db,id).unwrap();
        assert_eq!(serde_json::to_vec(&restored.pending).unwrap(),
            serde_json::to_vec(&original.archive.pending).unwrap());
        assert!(db.execute("UPDATE archive_native_content SET state_input_max_state=2,
            state_input_max_signed=1,state_input_max_real=2.0", []).is_err());
    }

    #[test]
    fn child_ids_survive_disk_reopen_and_root_identity_conflicts_remain_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("archive.db");
        let mut db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);").unwrap();
        db.execute_batch(DDL).unwrap();
        let id = CommandId::new();
        insert_command(&db, id);
        let mut original = record(id);
        let mut message = native_message("root");
        message["content"][0]["id"] = json!("child\0text");
        message["content"][1]["id"] = json!("child-tool");
        original.archive.pending = Some(ArchiveBatch {
            session_id: "ses".into(), revision: 1, captured_unix_ms: 1,
            final_scan_complete: false, messages: vec![message],
        });
        let tx = db.transaction().unwrap();
        save(&tx, &original).unwrap();
        tx.commit().unwrap();
        drop(db);
        let db = Connection::open(&path).unwrap();
        let restored = load(&db, id).unwrap();
        assert_eq!(serde_json::to_vec(&restored.pending).unwrap(),
            serde_json::to_vec(&original.archive.pending).unwrap());
        let mut conflicting = json!({"id":"different-root"});
        let error = bind_message_identity(&mut conflicting, "root").unwrap_err();
        assert!(error.to_string().contains("differs from the outbox identity"));
        assert_eq!(conflicting, json!({"id":"different-root"}));
    }

    fn files_message() -> Value {
        json!({
            "id": "msg_files",
            "__yoloforge_files_v1": [
                {"uri": "file:///a\u{0}b", "name": "a.bin", "mime": "application/octet-stream",
                 "status": "captured", "sha256": "a".repeat(64), "data": "AAEC"},
                {"uri": "x", "name": "y", "mime": "z", "status": "unavailable"}
            ]
        })
    }

    fn publication_message(id: CommandId) -> Value {
        json!({
            "id": format!("factory_publication_{id}"),
            "type": PUBLICATION_ARCHIVE_TYPE,
            "time": {"created": u64::MAX},
            "publication": {"unix_ms": u64::MAX, "outcome": "not_published"}
        })
    }

    fn blob(name: &str, bytes: u64, offset: u64) -> Pending {
        Pending {
            file: ArchiveBlob {
                sha256: "b".repeat(64),
                bytes,
                uri: format!("file:///spool/{name}\u{0}"),
                name: name.into(),
                mime: "application/octet-stream".into(),
                message_id: format!("msg\u{0}{name}"),
                source_revision: u64::MAX,
                captured_unix_ms: u64::MAX,
            },
            offset,
            path: PathBuf::from(format!("/spool/{name}")),
        }
    }

    fn full_record(id: CommandId) -> Record {
        let mut record = record(id);
        record.archive.native_archived = true;
        record.archive.supplement_scan_complete = true;
        record.archive.supplement_after = u64::MAX;
        record.archive.retry_after_ms = u64::MAX;
        record.archive.backfill_failures = 255;
        record.archive.backfill_error = "error\u{0}text".into();
        record.archive.revision = u64::MAX - 1;
        record.archive.next = Some("cursor\u{0}next".into());
        record.archive.final_scan = true;
        record.archive.native_final_page_queued = true;
        record.archive.finished = true;
        record.archive.pending = Some(ArchiveBatch {
            session_id: "ses_a\u{0}b".into(),
            revision: u64::MAX,
            captured_unix_ms: u64::MAX,
            final_scan_complete: true,
            messages: vec![
                native_message("msg_a\u{0}id"),
                publication_message(id),
                files_message(),
                native_message("msg_b"),
            ],
        });
        record.archive.blobs = vec![
            blob("a", u64::MAX, u64::MAX),
            blob("b", 5, 0),
        ];
        record
    }

    #[test]
    fn cursor_messages_and_blobs_round_trip_exactly() {
        let mut db = database();
        let id = CommandId::new();
        insert_command(&db, id);
        let record = full_record(id);
        let tx = db.transaction().unwrap();
        save(&tx, &record).unwrap();
        tx.commit().unwrap();
        let loaded = load(&db, id).unwrap();
        assert_eq!(
            serde_json::to_value(&loaded).unwrap(),
            serde_json::to_value(&record.archive).unwrap()
        );
        // Message order, IDs, NUL bytes and u64 limits survive together.
        let batch = loaded.pending.unwrap();
        assert_eq!(batch.messages[0]["id"], json!("msg_a\u{0}id"));
        assert_eq!(batch.messages[1]["type"], json!(PUBLICATION_ARCHIVE_TYPE));
        assert_eq!(batch.messages[3]["id"], json!("msg_b"));
        assert_eq!(loaded.blobs[0].offset, u64::MAX);
        assert_eq!(loaded.blobs[0].file.bytes, u64::MAX);
    }

    #[test]
    fn stale_outbox_and_blob_rewinds_are_rejected_without_losing_the_original() {
        let mut db = database();
        let id = CommandId::new();
        insert_command(&db, id);
        let record = full_record(id);
        let tx = db.transaction().unwrap();
        save(&tx, &record).unwrap();
        tx.commit().unwrap();
        let original = serde_json::to_value(load(&db, id).unwrap()).unwrap();

        let stale = self::record(id);
        let tx = db.transaction().unwrap();
        let error = save(&tx, &stale).unwrap_err().to_string();
        assert!(error.contains("pending archive revision"), "{error}");
        drop(tx);
        assert_eq!(
            serde_json::to_value(load(&db, id).unwrap()).unwrap(),
            original
        );

        let mut rewound = record.clone();
        rewound.archive.blobs[0].offset = 0;
        let tx = db.transaction().unwrap();
        let error = save(&tx, &rewound).unwrap_err().to_string();
        assert!(error.contains("progress moved backwards"), "{error}");
        drop(tx);
        assert_eq!(
            serde_json::to_value(load(&db, id).unwrap()).unwrap(),
            original
        );

        // A confirmed revision may clear the outbox, and blob progress may advance.
        let mut advanced = record.clone();
        advanced.archive.revision = record.archive.pending.as_ref().unwrap().revision;
        advanced.archive.pending = None;
        advanced.archive.blobs[1].offset = 5;
        let tx = db.transaction().unwrap();
        save(&tx, &advanced).unwrap();
        tx.commit().unwrap();
        let loaded = load(&db, id).unwrap();
        assert!(loaded.pending.is_none());
        assert_eq!(loaded.blobs[1].offset, 5);
    }

    #[test]
    fn remote_openart_model_list_round_trips_through_the_relational_outbox() {
        let mut db=database();
        let id=CommandId::new();
        insert_command(&db,id);
        let message=json!({"id":"msg_openart_models","type":"assistant","content":[{
            "type":"tool",
            "name":"yfr-mcp-4a5b8248-0f8c-4b1c-86f3-13bd31d8293b-1_openart_model_list",
            "state":{"status":"completed","input":{},
                "content":[{"type":"text","text":"{\"models\":[{\"id\":\"test-model\",\"credits\":2}]}"}],
                "metadata":{"truncated":false}}
        }]});
        let mut record=record(id);
        record.archive.pending=Some(ArchiveBatch {
            session_id:"ses_openart".into(),revision:1,captured_unix_ms:1,
            final_scan_complete:true,messages:vec![message.clone()],
        });
        for (tool,input) in [
            ("openart_model_form_get",json!({"model":"image-model","mode":"text2image"})),
            ("openart_model_cost",json!({"model":"image-model","mode":"text2image",
                "params":{"background":"transparent","aspectRatio":"1:1"}})),
            ("openart_generate_image",json!({"model":"image-model","mode":"text2image",
                "params":{"background":"transparent","aspectRatio":"21:9","prompt":"Driftwood\u{0}界"}})),
            ("openart_creation_wait",json!({"historyId":"history","timeoutSeconds":120})),
        ] {
            record.archive.pending.as_mut().unwrap().messages.push(json!({
                "id":format!("msg_{tool}"),"type":"assistant","content":[{
                    "type":"tool","name":format!("yfr-mcp-4a5b8248-0f8c-4b1c-86f3-13bd31d8293b-1_{tool}"),
                    "state":{"status":"completed","input":input,
                        "content":[{"type":"text","text":"{\"status\":\"COMPLETED\"}"}]}
                }]}));
        }
        let tx=db.transaction().unwrap();
        save(&tx,&record).unwrap();
        tx.commit().unwrap();
        let loaded=load(&db,id).unwrap();
        let messages=loaded.pending.unwrap().messages;
        assert_eq!(messages.len(),5);
        for (actual,expected) in messages.iter().zip(&record.archive.pending.as_ref().unwrap().messages) {
            assert!(factory_core::native_value_exact_eq(actual,expected));
        }
    }

    #[test]
    fn unknown_native_field_is_an_actionable_diagnostic_and_rolls_back() {
        let mut db = database();
        let id = CommandId::new();
        insert_command(&db, id);
        let mut record = record(id);
        record.archive.pending = Some(ArchiveBatch {
            session_id: "ses".into(),
            revision: 1,
            captured_unix_ms: 1,
            final_scan_complete: false,
            messages: vec![json!({"id": "msg_unknown", "future": {"field": 1}})],
        });
        let tx = db.transaction().unwrap();
        let error = save(&tx, &record).unwrap_err();
        assert!(crate::archive::adapter_failure(&error), "The Runner must recognize this as a command-local import failure");
        let error = error.to_string();
        assert!(error.contains(&id.to_string()), "{error}");
        assert!(error.contains("msg_unknown"), "{error}");
        assert!(error.contains("missing adapter"), "{error}");
        drop(tx);
        assert!(load(&db, id).unwrap().pending.is_none());
        let other = CommandId::new();
        insert_command(&db, other);
        let mut next = self::record(other);
        next.archive.pending = Some(ArchiveBatch {
            session_id:"other".into(), revision:1, captured_unix_ms:1, final_scan_complete:true,
            messages:vec![json!({"id":"msg_other","type":"assistant","content":[{"type":"text","text":"retained"}]})],
        });
        let tx = db.transaction().unwrap();
        save(&tx, &next).unwrap();
        tx.commit().unwrap();
        assert!(load(&db, other).unwrap().pending.is_some(), "An incompatible session must not block other archives");
    }

    #[test]
    fn ddl_covers_the_shared_native_contract_exactly() {
        let db = database();
        for table in TABLES {
            let mut statement = db
                .prepare(&format!("PRAGMA table_info(\"{}\")", table.name))
                .unwrap();
            let columns = statement
                .query_map([], |row| row.get::<_, String>(1))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
            let mut expected = vec!["command_id".to_owned(), "message_ordinal".to_owned()];
            if table.parent.is_none() {
                expected.push("native_id_present".into());
                expected.push("message_id".into());
                expected.push("adapter_version".into());
            }
            expected.extend(table.positions.iter().map(|position| (*position).to_owned()));
            for column in table.columns {
                for (suffix, _) in slots(column.kind) {
                    expected.push(format!("{}_{}", column.name, suffix));
                }
            }
            assert_eq!(columns, expected, "table {}", table.name);
        }
        let mut statement = db
            .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name LIKE 'archive_native%' ORDER BY name")
            .unwrap();
        let stored = statement
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        let mut expected = TABLES.iter().map(|table| table.name.to_owned()).collect::<Vec<_>>();
        expected.extend([
            "archive_native_attachment_entries".to_owned(),
            "archive_native_attachments".to_owned(),
            "archive_native_publication".to_owned(),
        ]);
        expected.sort();
        assert_eq!(stored, expected);
    }

    thread_local! {
        static TRACE_COUNT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    fn trace_query(_event: rusqlite::trace::TraceEvent<'_>) {
        TRACE_COUNT.with(|count| count.set(count.get() + 1));
    }

    #[test]
    fn load_relation_count_is_independent_of_message_count() {
        fn counted(messages: usize) -> usize {
            let mut db = database();
            let id = CommandId::new();
            insert_command(&db, id);
            let mut record = record(id);
            record.archive.pending = Some(ArchiveBatch {
                session_id: "ses".into(),
                revision: 1,
                captured_unix_ms: 1,
                final_scan_complete: false,
                messages: (0..messages)
                    .map(|index| {
                        if index == 0 {
                            publication_message(id)
                        } else {
                            let mut message = native_message(&format!("msg_{index}"));
                            message[ARCHIVE_FILES_KEY] =
                                files_message()[ARCHIVE_FILES_KEY].clone();
                            message
                        }
                    })
                    .collect(),
            });
            record.archive.blobs = vec![blob("a", 5, 0)];
            let tx = db.transaction().unwrap();
            save(&tx, &record).unwrap();
            tx.commit().unwrap();
            // Real SQLite statement trace, installed only around the read.
            TRACE_COUNT.with(|count| count.set(0));
            db.trace_v2(rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT, Some(trace_query));
            let loaded = load(&db, id).unwrap();
            db.trace_v2(rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT, None);
            assert_eq!(loaded.pending, record.archive.pending);
            TRACE_COUNT.with(|count| count.get())
        }
        let two = counted(2);
        let many = counted(20);
        assert_eq!(
            two, many,
            "one read per typed relation, independent of the message count"
        );
        // Cursor + blobs + batch header + native tables + two attachment
        // relations + publication. The actual SQLite trace covers every read.
        assert_eq!(many, TABLES.len() + 6);
    }

    #[test]
    fn pending_revision_rejects_zero_sign_rewrite() {
        let mut db = database();
        let id = CommandId::new();
        insert_command(&db, id);
        let mut original = record(id);
        original.archive.pending = Some(ArchiveBatch {
            session_id: "ses".into(),
            revision: 1,
            captured_unix_ms: 1,
            final_scan_complete: false,
            messages: vec![json!({"id":"msg_zero","time":{"created":-0.0}})],
        });
        let tx = db.transaction().unwrap();
        save(&tx, &original).unwrap();
        tx.commit().unwrap();
        let mut changed = original.clone();
        changed.archive.pending.as_mut().unwrap().messages[0]["time"]["created"] = json!(0.0);
        let tx = db.transaction().unwrap();
        let error = save(&tx, &changed).unwrap_err().to_string();
        assert!(error.contains("pending archive revision"), "{error}");
        drop(tx);
        let loaded = load(&db, id).unwrap();
        assert_eq!(
            serde_json::to_vec(&loaded.pending).unwrap(),
            serde_json::to_vec(&original.archive.pending).unwrap()
        );
    }

    #[test]
    fn negative_zero_survives_disk_reopen_in_every_numeric_variant() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("archive.sqlite");
        let id = CommandId::new();
        let mut original = record(id);
        let values = [-0.0_f64, 0.0, -1.5, 1.5];
        original.archive.pending = Some(ArchiveBatch {
            session_id: "ses".into(),
            revision: 1,
            captured_unix_ms: 1,
            final_scan_complete: false,
            messages: values.iter().enumerate().map(|(index, number)| json!({
                "id": format!("msg_{index}"),
                "type": "assistant",
                "time": {"created": number},
                "cost": number,
                "tokens": number,
                "content": [{"type":"text","text":"retained","time":{"created":number}}]
            })).collect(),
        });
        {
            let mut db = Connection::open(&path).unwrap();
            db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);").unwrap();
            db.execute_batch(DDL).unwrap();
            insert_command(&db, id);
            let tx = db.transaction().unwrap();
            save(&tx, &original).unwrap();
            tx.commit().unwrap();
        }
        let db = Connection::open(&path).unwrap();
        let loaded = load(&db, id).unwrap();
        let batch = loaded.pending.as_ref().unwrap();
        for (message, expected) in batch.messages.iter().zip(values) {
            for pointer in ["/time/created", "/cost", "/tokens", "/content/0/time/created"] {
                let actual = message.pointer(pointer).unwrap().as_f64().unwrap();
                assert_eq!(actual.to_bits(), expected.to_bits(), "{pointer}");
                assert_eq!(actual.is_sign_negative(), expected.is_sign_negative(), "{pointer}");
            }
        }
        assert_eq!(
            serde_json::to_string(&loaded.pending).unwrap(),
            serde_json::to_string(&original.archive.pending).unwrap(),
        );
    }

    #[test]
    fn observed_provider_native_fields_survive_disk_reopen() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("observed-native.sqlite");
        let id = CommandId::new();
        let mut original = record(id);
        // Names/types are census-backed; all values are synthetic, never
        // production encrypted reasoning or other provider-private contents.
        original.archive.pending = Some(ArchiveBatch {
            session_id: "ses_fixture".into(), revision: 1, captured_unix_ms: 1,
            final_scan_complete: false,
            messages: vec![
                json!({"id":"msg_fixture_native","type":"assistant",
                    "native":{"responseId":"resp_fixture","serviceTier":"default"},
                    "content":[{"type":"text","text":"fixture",
                        "native":{"itemId":"item_fixture","phase":"final_answer"}},
                        {"type":"reasoning","text":"","native":{"itemId":"reasoning_fixture",
                            "reasoningEncryptedContent":"synthetic-only\u{0}界\n"}}]}),
                json!({"id":"msg_fixture_shapes","native":{"itemId":"","responseId":null,
                    "serviceTier":"","phase":null,"reasoningEncryptedContent":""},
                    "content":[{"type":"text","text":"","native":{}},
                        {"type":"text","text":"","native":null},{"type":"text","text":""}]}),
                publication_message(id),
                {
                    let mut fixture: serde_json::Value = serde_json::from_str(include_str!(concat!(env!("CARGO_MANIFEST_DIR"),
                        "/../factory-core/tests/fixtures/native_archive_census.json"))).unwrap();
                    // Runner publication notices have their own strict envelope;
                    // this combined codec fixture exercises native metadata here.
                    fixture.as_object_mut().unwrap().remove("publication");
                    fixture
                },
            ],
        });
        {
            let mut db = Connection::open(&path).unwrap();
            db.execute_batch("PRAGMA foreign_keys=ON; CREATE TABLE commands(id TEXT PRIMARY KEY NOT NULL);").unwrap();
            db.execute_batch(DDL).unwrap();
            insert_command(&db, id);
            let tx = db.transaction().unwrap();
            save(&tx, &original).unwrap();
            tx.commit().unwrap();
        }
        let db = Connection::open(&path).unwrap();
        let loaded = load(&db, id).unwrap();
        assert_eq!(serde_json::to_string(&loaded.pending).unwrap(),
            serde_json::to_string(&original.archive.pending).unwrap());
        let messages=&loaded.pending.as_ref().unwrap().messages;
        assert!(messages[1]["native"]["responseId"].is_null());
        assert_eq!(messages[1]["native"]["itemId"],"");
        assert!(messages[1]["content"][2].get("native").is_none());
    }

    #[test]
    fn ordered_u64_columns_reject_non_fixed_width_values() {
        let db = database();
        let id = CommandId::new();
        insert_command(&db, id);
        let error = db.execute(
            "INSERT INTO archive_cursors(command_id,native_archived,supplement_scan_complete,
                supplement_after,retry_after_ms,backfill_failures,backfill_error,revision,
                \"next\",final_scan,native_final_page_queued,finished)
             VALUES(?1,0,0,'0','1',0,'','0',NULL,0,0,0)",
            [id.to_string()],
        );
        assert!(error.is_err(), "retry time must stay fixed width");
    }
}
