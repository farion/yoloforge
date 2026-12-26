//! Relational storage and lossless migration for structured external/journal
//! records: `questions`, `archive_messages`, `events`, and `requests`.
//!
//! Domain attributes are stored as first-class typed columns so SQL queries
//! never parse or construct JSON. Nested OpenCode/event/receipt structures are
//! stored as normalized typed tree nodes (`bool`, `bigint`, `numeric(20,0)`,
//! `double precision`, raw UTF-8 `bytea`, `array`, `object`) with bulk `UNNEST`
//! writes and linear O(N) reconstruction.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[path = "event_replay.rs"]
pub(super) mod event_replay;
#[path = "event_replay/history_migration.rs"]
mod event_replay_history_migration;

pub(super) fn migrate_event_replay_contracts(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(event_replay_history_migration::SQL)?;
    Ok(())
}

pub(super) fn migrate_event_replay(tx: &Transaction<'_>) -> anyhow::Result<()> {
    event_replay::migrate(tx)
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct FlatNode {
    pub node_id: i32,
    pub parent_id: Option<i32>,
    pub key_utf8: Option<Vec<u8>>,
    pub array_index: Option<i32>,
    pub kind: &'static str,
    pub bool_value: Option<bool>,
    pub int_value: Option<i64>,
    pub uint_value: Option<u64>,
    pub float_value: Option<f64>,
    pub text_utf8: Option<Vec<u8>>,
}

pub(super) fn flatten_value(root: &serde_json::Value) -> Vec<FlatNode> {
    fn visit(
        value: &serde_json::Value,
        parent_id: Option<i32>,
        key_utf8: Option<Vec<u8>>,
        array_index: Option<i32>,
        out: &mut Vec<FlatNode>,
    ) {
        let node_id = out.len() as i32;
        match value {
            serde_json::Value::Null => out.push(FlatNode {
                node_id, parent_id, key_utf8, array_index, kind: "null",
                bool_value: None, int_value: None, uint_value: None, float_value: None, text_utf8: None,
            }),
            serde_json::Value::Bool(b) => out.push(FlatNode {
                node_id, parent_id, key_utf8, array_index, kind: "bool",
                bool_value: Some(*b), int_value: None, uint_value: None, float_value: None, text_utf8: None,
            }),
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    out.push(FlatNode {
                        node_id, parent_id, key_utf8, array_index, kind: "int",
                        bool_value: None, int_value: Some(i), uint_value: None, float_value: None, text_utf8: None,
                    });
                } else if let Some(u) = n.as_u64() {
                    out.push(FlatNode {
                        node_id, parent_id, key_utf8, array_index, kind: "uint",
                        bool_value: None, int_value: None, uint_value: Some(u), float_value: None, text_utf8: None,
                    });
                } else {
                    out.push(FlatNode {
                        node_id, parent_id, key_utf8, array_index, kind: "float",
                        bool_value: None, int_value: None, uint_value: None, float_value: n.as_f64(), text_utf8: None,
                    });
                }
            }
            serde_json::Value::String(s) => out.push(FlatNode {
                node_id, parent_id, key_utf8, array_index, kind: "text",
                bool_value: None, int_value: None, uint_value: None, float_value: None,
                text_utf8: Some(s.as_bytes().to_vec()),
            }),
            serde_json::Value::Array(items) => {
                out.push(FlatNode {
                    node_id, parent_id, key_utf8, array_index, kind: "array",
                    bool_value: None, int_value: None, uint_value: None, float_value: None, text_utf8: None,
                });
                for (idx, item) in items.iter().enumerate() {
                    visit(item, Some(node_id), None, Some(idx as i32), out);
                }
            }
            serde_json::Value::Object(map) => {
                out.push(FlatNode {
                    node_id, parent_id, key_utf8, array_index, kind: "object",
                    bool_value: None, int_value: None, uint_value: None, float_value: None, text_utf8: None,
                });
                for (k, v) in map {
                    visit(v, Some(node_id), Some(k.as_bytes().to_vec()), None, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    visit(root, None, None, None, &mut out);
    out
}

pub(super) fn unflatten_nodes(nodes: &[FlatNode]) -> Result<serde_json::Value> {
    if nodes.is_empty() {
        return Err(StoreError::Internal);
    }
    let len = nodes.len();
    let mut children: Vec<Vec<(Option<String>, serde_json::Value)>> = (0..len).map(|_| Vec::new()).collect();
    let mut root_val = None;
    for i in (0..len).rev() {
        let node = &nodes[i];
        if node.node_id as usize != i {
            return Err(StoreError::Internal);
        }
        let val = match node.kind {
            "null" => serde_json::Value::Null,
            "bool" => serde_json::Value::Bool(node.bool_value.ok_or(StoreError::Internal)?),
            "int" => serde_json::Value::Number(node.int_value.ok_or(StoreError::Internal)?.into()),
            "uint" => serde_json::Value::Number(node.uint_value.ok_or(StoreError::Internal)?.into()),
            "float" => {
                let f = node.float_value.ok_or(StoreError::Internal)?;
                serde_json::Number::from_f64(f)
                    .map(serde_json::Value::Number)
                    .unwrap_or(serde_json::Value::Null)
            }
            "text" => {
                let bytes = node.text_utf8.as_ref().ok_or(StoreError::Internal)?;
                serde_json::Value::String(String::from_utf8(bytes.clone()).map_err(|_| StoreError::Internal)?)
            }
            "array" => {
                let items = std::mem::take(&mut children[i])
                    .into_iter()
                    .rev()
                    .map(|(_, v)| v)
                    .collect();
                serde_json::Value::Array(items)
            }
            "object" => {
                let mut map = serde_json::Map::new();
                for (k, v) in std::mem::take(&mut children[i]).into_iter().rev() {
                    map.insert(k.ok_or(StoreError::Internal)?, v);
                }
                serde_json::Value::Object(map)
            }
            _ => return Err(StoreError::Internal),
        };
        if i == 0 {
            root_val = Some(val);
        } else {
            let parent = node.parent_id.ok_or(StoreError::Internal)? as usize;
            if parent >= i {
                return Err(StoreError::Internal);
            }
            let key = node
                .key_utf8
                .as_ref()
                .map(|b| String::from_utf8(b.clone()).map_err(|_| StoreError::Internal))
                .transpose()?;
            children[parent].push((key, val));
        }
    }
    root_val.ok_or(StoreError::Internal)
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

// Bound encoded parameter bytes as well as row count. A node may contain a
// complete native text/attachment; batching thousands of those by row count
// alone exhausts PostgreSQL memory while parsing the UNNEST parameters.
fn node_batch_len(rows: &[(String, FlatNode)]) -> usize {
    let mut bytes=0usize;
    let mut count=0;
    for (owner,node) in rows.iter().take(256) {
        let next=512usize.saturating_add(owner.len().saturating_mul(2))
            .saturating_add(node.key_utf8.as_ref().map_or(0,|v|v.len()).saturating_mul(2))
            .saturating_add(node.text_utf8.as_ref().map_or(0,|v|v.len()).saturating_mul(2));
        if count>0&&bytes.saturating_add(next)>1_048_576 {break;}
        bytes=bytes.saturating_add(next);
        count+=1;
    }
    count
}

pub(super) fn insert_nodes_batch(
    tx: &Transaction<'_>,
    table: &str,
    owner_col: &str,
    owner_cast: &str,
    rows: &[(String, FlatNode)],
) -> Result<()> {
    let mut remaining=rows;
    while !remaining.is_empty() {
        // A single large scalar is written intact on its own, never truncated.
        let (chunk,rest)=remaining.split_at(node_batch_len(remaining));
        remaining=rest;
        let mut owners = Vec::with_capacity(chunk.len());
        let mut node_ids = Vec::with_capacity(chunk.len());
        let mut parent_ids = Vec::with_capacity(chunk.len());
        let mut keys_hex = Vec::with_capacity(chunk.len());
        let mut array_idxs = Vec::with_capacity(chunk.len());
        let mut kinds = Vec::with_capacity(chunk.len());
        let mut bools = Vec::with_capacity(chunk.len());
        let mut ints = Vec::with_capacity(chunk.len());
        let mut uints = Vec::with_capacity(chunk.len());
        let mut floats = Vec::with_capacity(chunk.len());
        let mut texts_hex = Vec::with_capacity(chunk.len());

        for (owner, n) in chunk {
            owners.push(owner.clone());
            node_ids.push(n.node_id.to_string());
            parent_ids.push(n.parent_id.map(|v| v.to_string()));
            keys_hex.push(n.key_utf8.as_deref().map(hex_encode));
            array_idxs.push(n.array_index.map(|v| v.to_string()));
            kinds.push(n.kind.to_owned());
            bools.push(n.bool_value.map(|v| if v { "1".into() } else { "0".into() }));
            ints.push(n.int_value.map(|v| v.to_string()));
            uints.push(n.uint_value.map(|v| v.to_string()));
            floats.push(n.float_value.map(|v| v.to_string()));
            texts_hex.push(n.text_utf8.as_deref().map(hex_encode));
        }

        tx.execute(
            &format!(
                "INSERT INTO {table}({owner_col},node_id,parent_id,key_utf8,array_index,value_kind,
                    bool_value,int_value,uint_value,float_value,text_utf8)
                 SELECT u.o::{owner_cast},u.nid,u.pid,
                    CASE WHEN u.kh IS NULL THEN NULL ELSE decode(u.kh,'hex') END,
                    u.ai,u.vk,u.bv,u.iv,u.uv,u.fv,
                    CASE WHEN u.th IS NULL THEN NULL ELSE decode(u.th,'hex') END
                 FROM unnest(
                    $1::text[],$2::int[],$3::int[],$4::text[],$5::int[],
                    $6::text[],$7::boolean[],$8::bigint[],$9::numeric[],
                    $10::double precision[],$11::text[]
                 ) AS u(o,nid,pid,kh,ai,vk,bv,iv,uv,fv,th)"
            ),
            params![
                owners, node_ids, parent_ids, keys_hex, array_idxs, kinds, bools, ints, uints, floats, texts_hex
            ],
        )?;
    }
    Ok(())
}

pub(super) fn read_node(row: &pg::Row, offset: usize) -> pg::Result<FlatNode> {
    let kind_owned: String = row.get(offset + 4)?;
    let kind: &'static str = match kind_owned.as_str() {
        "null" => "null",
        "bool" => "bool",
        "int" => "int",
        "uint" => "uint",
        "float" => "float",
        "text" => "text",
        "array" => "array",
        "object" => "object",
        _ => return Err(pg::Error::Conversion),
    };
    let uint_value = row
        .get::<_, Option<String>>(offset + 7)?
        .map(|s| s.parse::<u64>().map_err(|_| pg::Error::Conversion))
        .transpose()?;
    Ok(FlatNode {
        node_id: row.get(offset)?,
        parent_id: row.get(offset + 1)?,
        key_utf8: row.get(offset + 2)?,
        array_index: row.get(offset + 3)?,
        kind,
        bool_value: row.get(offset + 5)?,
        int_value: row.get(offset + 6)?,
        uint_value,
        float_value: row.get(offset + 8)?,
        text_utf8: row.get(offset + 9)?,
    })
}

pub(super) const NODE_SELECT: &str = "node_id,parent_id,key_utf8,array_index,value_kind,bool_value,int_value,uint_value::text,float_value,text_utf8";

pub(super) fn value_has_attachment(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::String(s) => s.starts_with("data:") && s.contains(";base64,"),
        serde_json::Value::Array(items) => items.iter().any(value_has_attachment),
        serde_json::Value::Object(map) => {
            let has_mime = map.get("mime").or_else(|| map.get("mimeType")).or_else(|| map.get("mediaType"))
                .is_some_and(serde_json::Value::is_string);
            let has_data = map.get("data").and_then(serde_json::Value::as_str).is_some_and(|s| !s.is_empty());
            if has_mime && has_data {
                return true;
            }
            if let Some(uri) = map.get("uri").and_then(serde_json::Value::as_str) {
                if uri.starts_with("data:") && uri.contains(";base64,") {
                    return true;
                }
            }
            map.values().any(value_has_attachment)
        }
        _ => false,
    }
}

fn collect_input_hashes(value: &serde_json::Value, out: &mut BTreeSet<String>) {
    let mut inspect_array = |arr: Option<&Vec<serde_json::Value>>| {
        if let Some(items) = arr {
            for item in items {
                if let Some(data) = item.get("data").and_then(serde_json::Value::as_str) {
                    out.insert(format!("{:x}", Sha256::digest(data.as_bytes())));
                }
            }
        }
    };
    inspect_array(value.get("files").and_then(serde_json::Value::as_array));
    inspect_array(value.get("images").and_then(serde_json::Value::as_array));
    inspect_array(value.pointer("/agent_spec/files").and_then(serde_json::Value::as_array));
    inspect_array(value.pointer("/agent_spec/images").and_then(serde_json::Value::as_array));
    inspect_array(value.pointer("/followup/files").and_then(serde_json::Value::as_array));
    inspect_array(value.pointer("/followup/images").and_then(serde_json::Value::as_array));
}

fn collect_scope_ids(value: &serde_json::Value, out: &mut BTreeSet<String>) {
    match value {
        serde_json::Value::Array(items) => {
            for item in items { collect_scope_ids(item, out); }
        }
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                if matches!(k.as_str(), "id" | "ticket_id" | "command_id" | "root_command_id") {
                    if let Some(s) = v.as_str() {
                        out.insert(s.to_owned());
                    }
                }
                collect_scope_ids(v, out);
            }
        }
        _ => {}
    }
}

// ============================================================================
// 1. Questions
// ============================================================================

// Only the one-time schema-74 migration may read the former answer tree.

pub(super) const QUESTION_HEADER_COLS: &str = "q.id,q.command_id,q.session_id,q.revision::text AS revision,
    q.kind,q.external_id,q.state,q.answer_request,q.orchestration_note";

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/structured_storage/support/stateless_question_metadata_bounds_unicode_without_changing_originals.rs"));

// ============================================================================
// 2. Native Archive Messages
// ============================================================================

#[path = "native_archive_storage.rs"]
mod native_archive_storage;
#[path = "native_archive_reads.rs"]
mod native_archive_reads;

pub(super) fn archive_header_query(sql: &str) -> String {
    native_archive_reads::query(sql)
}

pub(super) fn archive_purge_page_query() -> String {
    native_archive_reads::purge_page_query()
}

pub(super) fn archive_file_reference_query() -> String {
    native_archive_reads::file_reference_sql()
}

pub(super) fn migrate_native_archive(tx: &Transaction<'_>) -> anyhow::Result<()> {
    native_archive_storage::migrate(tx)
}
pub(super) fn prepare_legacy_archive(tx:&Transaction<'_>)->Result<bool> {
    native_archive_storage::ensure_legacy_columns(tx)
}
pub(super) fn ensure_native_payload(tx:&Transaction<'_>)->Result<()> {
    native_archive_storage::ensure_native_payload(tx)
}
pub(super) fn ensure_metadata_payload(tx:&Transaction<'_>)->Result<()> {
    native_archive_storage::ensure_metadata_payload(tx)
}
pub(super) fn remove_legacy_archive(tx:&Transaction<'_>)->Result<()> {
    native_archive_storage::remove_legacy_tool_storage(tx)
}

pub(super) fn insert_archive_message(
    tx: &Transaction<'_>,
    command_id: CommandId,
    message_id: &str,
    fingerprint: &str,
    sample_revision: u64,
    captured_unix_ms: u64,
    message: &serde_json::Value,
    encoded_len: usize,
) -> Result<u64> {
    native_archive_storage::validate_identity(&command_id.to_string(), message_id, message)
        .map_err(|e| {eprintln!("{e}"); StoreError::Invalid("Unsupported native archive adapter; see command/message diagnostic")})?;
    let seq: u64 = tx.query_row(
        "INSERT INTO archive_messages(command_id,message_id,fingerprint,sample_revision,captured_unix_ms,
            estimated_bytes)
         VALUES($1,$2,$3,$4,$5,$6)
         RETURNING sequence",
        params![
            command_id.to_string(),
            message_id,
            fingerprint,
            sample_revision,
            captured_unix_ms,
            i32::try_from(encoded_len).map_err(|_|StoreError::Invalid("Archive message too large"))?,
        ],
        |r| r.get(0),
    )?;
    native_archive_storage::save(tx, seq, message)?;
    Ok(seq)
}

pub(super) fn update_archive_message(
    tx: &Transaction<'_>,
    sequence: u64,
    fingerprint: &str,
    message: &serde_json::Value,
    encoded_len: usize,
) -> Result<()> {
    let (command, message_id): (String,String) = tx.query_row(
        "SELECT command_id,message_id FROM archive_messages WHERE sequence=$1",
        [sequence], |r|Ok((r.get(0)?,r.get(1)?)))?;
    native_archive_storage::validate_identity(&command, &message_id, message)
        .map_err(|e| {eprintln!("{e}"); StoreError::Invalid("Unsupported native archive adapter; see command/message diagnostic")})?;
    tx.execute(
        "UPDATE archive_messages SET fingerprint=$2,estimated_bytes=$3
         WHERE sequence=$1",
        params![
            sequence, fingerprint, i32::try_from(encoded_len).map_err(|_|StoreError::Invalid("Archive message too large"))?,
        ],
    )?;
    native_archive_storage::save(tx, sequence, message)
}

pub(super) fn archive_messages_by_sequences(
    db: &Connection,
    sequences: &[u64],
) -> Result<BTreeMap<u64, serde_json::Value>> {
    native_archive_storage::load(db, sequences)
}

fn legacy_archive_messages_by_sequences(
    db: &Connection,
    sequences: &[u64],
) -> Result<BTreeMap<u64, serde_json::Value>> {
    let mut out = BTreeMap::new();
    if sequences.is_empty() {
        return Ok(out);
    }
    let ids: Vec<String> = sequences.iter().map(ToString::to_string).collect();
    let mut grouped: BTreeMap<u64, Vec<FlatNode>> = BTreeMap::new();
    let mut stmt = db.prepare(&format!(
        "SELECT sequence,{NODE_SELECT} FROM archive_message_nodes
         WHERE sequence=ANY($1::bigint[]) ORDER BY sequence,node_id"
    ))?;
    for row in stmt.query_map([ids], |r| Ok((r.get::<_, u64>(0)?, read_node(r, 1)?)))? {
        let (seq, node) = row?;
        grouped.entry(seq).or_default().push(node);
    }
    for (seq, nodes) in grouped {
        out.insert(seq, unflatten_nodes(&nodes)?);
    }
    Ok(out)
}

// ============================================================================
// 3. Events
// ============================================================================

struct EventMeta<'a> {
    project_id: Option<&'a str>,
    ticket_id: Option<&'a str>,
    command_id: Option<&'a str>,
    source_command_id: Option<&'a str>,
    reviewer_id: Option<&'a str>,
    previous_command_id: Option<&'a str>,
    previous_root_id: Option<&'a str>,
    retry_of_command_id: Option<&'a str>,
    requested_session_id: Option<&'a str>,
    entity_key: Option<&'a str>,
    entity_state: Option<&'a str>,
    command_kind: Option<&'a str>,
    agent_role: Option<&'a str>,
    agent_phase: Option<&'a str>,
    direct_merge: Option<bool>,
    action: Option<&'a str>,
    outcome: Option<&'a str>,
    reason: Option<&'a str>,
    solution: Option<&'a str>,
    mcp_blocker_id: Option<&'a str>,
    mcp_blocker_optional: Option<bool>,
    bool_flag: Option<bool>,
    boot_machine: Option<&'a str>,
    boot_id: Option<&'a str>,
    has_attachment: bool,
    input_hashes: BTreeSet<String>,
}

// ============================================================================
// 4. Request Receipts
// ============================================================================

pub(super) fn load_request_receipt(db: &Connection, id: RequestId, expected_fingerprint: &str, legacy: Option<&str>) -> Result<Option<serde_json::Value>> {
    if !request_receipt_applied(db,id,expected_fingerprint,legacy)? {return Ok(None);}
    Ok(Some(event_replay::request_value(db, &id.to_string())?))
}

pub(super) fn request_receipt_applied(db:&Connection,id:RequestId,expected_fingerprint:&str,legacy:Option<&str>)->Result<bool> {
    let key = id.to_string();
    let fingerprint: Option<(String, bool)> = db
        .query_row("SELECT fingerprint,legacy_knowledge_wire FROM requests WHERE id=$1", [&key], |r| Ok((r.get(0)?,r.get(1)?)))
        .optional()?;
    let Some((fp, legacy_wire)) = fingerprint else { return Ok(false); };
    super::mutation::receipt_matches(&fp,expected_fingerprint,legacy,legacy_wire)?;
    Ok(true)
}

pub(super) fn insert_request_receipt(
    tx: &Transaction<'_>,
    id: RequestId,
    fingerprint: &str,
    response: &serde_json::Value,
    response_type: Option<&str>,
) -> Result<()> {
    let key = id.to_string();
    let history_kind = event_replay::request_variant(&key, response, response_type)?;
    let has_attachment = value_has_attachment(response);
    tx.execute(
        "INSERT INTO requests(id,fingerprint,has_attachment,history_kind) VALUES($1,$2,$3,$4)",
        params![key, fingerprint, has_attachment, history_kind],
    )?;
    let scopes = event_replay::receipt_scopes(history_kind, response)?;
    if !scopes.is_empty() {
        tx.execute(
            "INSERT INTO request_scopes(request_id,scope_id) SELECT $1,scope FROM unnest($2::text[]) AS u(scope)",
            params![key, scopes.into_iter().collect::<Vec<_>>()],
        )?;
    }
    event_replay::save_request(tx, &key, response, response_type)
}

pub(super) fn update_request_receipt(tx: &Transaction<'_>, id: &str, response: &serde_json::Value) -> Result<()> {
    tx.atomic_journal_write(|tx| {
        let has_attachment = value_has_attachment(response);
        tx.execute("UPDATE requests SET has_attachment=$2 WHERE id=$1", params![id, has_attachment])?;
        event_replay::replace_request(tx, id, response)
    })
}

pub(super) fn load_request_value_by_str(db: &Connection, id: &str) -> Result<serde_json::Value> {
    event_replay::request_value(db, id)
}

// ============================================================================
// 5. Migration
// ============================================================================

pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_structured_values.sql"))?;
    tx.execute_batch(include_str!("../../postgres/075_question_answers.sql"))?;
    tx.execute_batch(include_str!("../../postgres/076_question_payloads.sql"))?;

    // 1. Questions
    {
        let mut after = 0u64;
        loop {
            let mut stmt = tx.prepare(
                "SELECT rowid,id,data FROM questions WHERE rowid>$1 ORDER BY rowid LIMIT 64",
            )?;
            let rows = stmt
                .query_map([after], |r| Ok((r.get::<_, u64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
                .collect::<pg::Result<Vec<_>>>()?;
            if rows.is_empty() { break; }
            for (rowid, id, raw) in rows {
                let q: Question = serde_json::from_str(&raw)?;
                anyhow::ensure!(q.id.to_string() == id, "Question ID mismatch at row {rowid}");
                save_question(tx, &q).map_err(|e| anyhow::anyhow!("Question {id}: {e:?}"))?;
                after = rowid;
            }
        }
    }

    // 2. Archive messages: decode original JSON once into closed relations.
    {
        tx.execute_batch(include_str!("../../postgres/077_native_archive.sql"))?;
        let mut after = 0u64;
        loop {
            let mut stmt = tx.prepare(
                "SELECT sequence,command_id,message_id,data FROM archive_messages WHERE sequence>$1 ORDER BY sequence LIMIT 16",
            )?;
            let rows = stmt
                .query_map([after], |r| Ok((r.get::<_, u64>(0)?, r.get::<_, String>(1)?,r.get::<_, String>(2)?,r.get::<_, String>(3)?)))?
                .collect::<pg::Result<Vec<_>>>()?;
            if rows.is_empty() { break; }
            for (seq, command_id, message_id, raw) in rows {
                let val: serde_json::Value = serde_json::from_str(&raw)?;
                native_archive_storage::validate_identity(&command_id,&message_id,&val)?;
                tx.execute(
                    "UPDATE archive_messages SET estimated_bytes=$2 WHERE sequence=$1",
                    params![seq, i32::try_from(raw.len())?],
                )?;
                native_archive_storage::save(tx,seq,&val)
                    .map_err(|e|anyhow::anyhow!("Command {command_id}, message {message_id}: native adapter {e:?}"))?;
                let restored=native_archive_storage::load(tx,&[seq])
                    .map_err(|e|anyhow::anyhow!("Verify archive {seq}: {e:?}"))?;
                anyhow::ensure!(restored.get(&seq).is_some_and(|value|native_value_exact_eq(value,&val)),
                    "Command {command_id}, message {message_id}: native archive roundtrip differs");
                after = seq;
            }
        }
    }

    // 3. Events (batched UNNEST)
    {
        let mut after = 0u64;
        loop {
            let mut stmt = tx.prepare(
                "SELECT sequence,kind,payload FROM events WHERE sequence>$1 ORDER BY sequence LIMIT 16",
            )?;
            let rows = stmt
                .query_map([after], |r| Ok((r.get::<_, u64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
                .collect::<pg::Result<Vec<_>>>()?;
            if rows.is_empty() { break; }
            let mut all_nodes = Vec::new();
            for (seq, kind, raw) in rows {
                let val: serde_json::Value = serde_json::from_str(&raw)?;
                let m = extract_event_meta(&kind, &val);
                tx.execute(
                    "UPDATE events SET project_id=$2,ticket_id=$3,command_id=$4,source_command_id=$5,
                        reviewer_id=$6,previous_command_id=$7,previous_root_id=$8,retry_of_command_id=$9,
                        requested_session_id=$10,entity_key=$11,entity_state=$12,command_kind=$13,
                        agent_role=$14,agent_phase=$15,direct_merge=$16,action=$17,outcome=$18,
                        reason=$19,solution=$20,mcp_blocker_id=$21,mcp_blocker_optional=$22,
                        bool_flag=$23,boot_machine=$24,boot_id=$25,has_attachment=$26
                     WHERE sequence=$1",
                    params![
                        seq, m.project_id, m.ticket_id, m.command_id, m.source_command_id,
                        m.reviewer_id, m.previous_command_id, m.previous_root_id, m.retry_of_command_id,
                        m.requested_session_id, m.entity_key, m.entity_state, m.command_kind,
                        m.agent_role, m.agent_phase, m.direct_merge, m.action, m.outcome,
                        m.reason, m.solution, m.mcp_blocker_id, m.mcp_blocker_optional,
                        m.bool_flag, m.boot_machine, m.boot_id, m.has_attachment,
                    ],
                )?;
                for digest in &m.input_hashes {
                    tx.execute(
                        "INSERT INTO event_input_hashes(sequence,digest) VALUES($1,$2) ON CONFLICT DO NOTHING",
                        params![seq, digest],
                    )?;
                }
                let owner = seq.to_string();
                for n in flatten_value(&val) {
                    all_nodes.push((owner.clone(), n));
                }
                after = seq;
            }
            insert_nodes_batch(tx, "event_nodes", "sequence", "bigint", &all_nodes)
                .map_err(|e| anyhow::anyhow!("Event nodes: {e:?}"))?;
        }
    }

    // 4. Requests (batched UNNEST)
    {
        let mut after = 0u64;
        loop {
            let mut stmt = tx.prepare(
                "SELECT rowid,id,response FROM requests WHERE rowid>$1 ORDER BY rowid LIMIT 16",
            )?;
            let rows = stmt
                .query_map([after], |r| Ok((r.get::<_, u64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
                .collect::<pg::Result<Vec<_>>>()?;
            if rows.is_empty() { break; }
            let mut all_nodes = Vec::new();
            for (rowid, id, raw) in rows {
                let val: serde_json::Value = serde_json::from_str(&raw)?;
                let has_attachment = value_has_attachment(&val);
                tx.execute("UPDATE requests SET has_attachment=$2 WHERE id=$1", params![id, has_attachment])?;
                let mut scopes = BTreeSet::new();
                collect_scope_ids(&val, &mut scopes);
                for scope in scopes {
                    tx.execute(
                        "INSERT INTO request_scopes(request_id,scope_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
                        params![id, scope],
                    )?;
                }
                for n in flatten_value(&val) {
                    all_nodes.push((id.clone(), n));
                }
                after = rowid;
            }
            insert_nodes_batch(tx, "request_nodes", "request_id", "text", &all_nodes)
                .map_err(|e| anyhow::anyhow!("Request nodes: {e:?}"))?;
        }
    }

    tx.execute_batch("
        ALTER TABLE questions DROP COLUMN data,
            ALTER COLUMN session_id SET NOT NULL, ALTER COLUMN revision SET NOT NULL,
            ALTER COLUMN state SET NOT NULL, ALTER COLUMN orchestration_note SET NOT NULL,
            ALTER COLUMN has_attachment SET NOT NULL;
        ALTER TABLE archive_messages DROP COLUMN data,
            ALTER COLUMN estimated_bytes SET NOT NULL;
        ALTER TABLE events DROP COLUMN payload,
            ALTER COLUMN has_attachment SET NOT NULL;
        ALTER TABLE requests DROP COLUMN response,
            ALTER COLUMN has_attachment SET NOT NULL;
    ")?;
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/store/structured_storage/tests.rs"]
mod tests;

#[path = "structured_storage/questions.rs"]
mod questions;
#[path = "structured_storage/events.rs"]
mod events;
pub(super) use questions::read_question_state;
pub(super) use questions::save_question;
pub(super) use questions::query_questions;
pub(super) use questions::legacy_question_payloads;
pub(super) use questions::legacy_question_answers;
pub(super) use questions::load_question;
pub(super) use questions::list_questions_metadata;
#[cfg(test)]
use questions::metadata_preview;
pub(super) use questions::attach_question_receipt_times;
use events::extract_event_meta;
pub(super) use events::insert_event;
pub(super) use events::event_payloads_by_sequences;
pub(super) use events::query_events;
pub(super) use events::update_event_payload;
pub(super) use events::problem_from_event_row;

pub(super) use questions::question_state_str;
