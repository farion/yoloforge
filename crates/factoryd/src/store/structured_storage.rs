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

pub(super) const EVENT_REPLAY_MIGRATION: &str = event_replay_history_migration::SQL;

pub(super) fn value_has_attachment(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::String(s) => s.starts_with("data:") && s.contains(";base64,"),
        serde_json::Value::Array(items) => items.iter().any(value_has_attachment),
        serde_json::Value::Object(map) => {
            let has_mime = map
                .get("mime")
                .or_else(|| map.get("mimeType"))
                .or_else(|| map.get("mediaType"))
                .is_some_and(serde_json::Value::is_string);
            let has_data = map
                .get("data")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|s| !s.is_empty());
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
    inspect_array(
        value
            .pointer("/agent_spec/files")
            .and_then(serde_json::Value::as_array),
    );
    inspect_array(
        value
            .pointer("/agent_spec/images")
            .and_then(serde_json::Value::as_array),
    );
    inspect_array(
        value
            .pointer("/followup/files")
            .and_then(serde_json::Value::as_array),
    );
    inspect_array(
        value
            .pointer("/followup/images")
            .and_then(serde_json::Value::as_array),
    );
}

// ============================================================================
// 1. Questions
// ============================================================================

// Only the one-time schema-74 migration may read the former answer tree.

pub(super) const QUESTION_HEADER_COLS: &str =
    "q.id,q.command_id,q.session_id,q.revision::text AS revision,
    q.kind,q.external_id,q.state,q.answer_request,q.orchestration_note";

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/structured_storage/support/stateless_question_metadata_bounds_unicode_without_changing_originals.rs"));

// ============================================================================
// 2. Native Archive Messages
// ============================================================================

mod archive_facts;
#[path = "native_archive_reads.rs"]
mod native_archive_reads;
#[path = "native_archive_storage.rs"]
mod native_archive_storage;

pub(super) fn archive_header_query(sql: &str) -> String {
    native_archive_reads::query(sql)
}

pub(super) fn archive_purge_page_query() -> String {
    native_archive_reads::purge_page_query()
}

pub(super) fn archive_file_reference_query() -> String {
    native_archive_reads::file_reference_sql()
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
    insert_archive_batch(
        tx,
        command_id,
        sample_revision,
        captured_unix_ms,
        &[(message_id, fingerprint.to_owned(), message, encoded_len)],
        &BTreeMap::new(),
    )?
    .pop()
    .ok_or(StoreError::Internal)
}

pub(super) fn insert_archive_batch(
    tx: &Transaction<'_>,
    id: CommandId,
    revision: u64,
    captured: u64,
    messages: &[(&str, String, &serde_json::Value, usize)],
    references: &BTreeMap<String, (u64, String, usize)>,
) -> Result<Vec<u64>> {
    if messages.is_empty() {
        return Ok(vec![]);
    }
    let command = id.to_string();
    let mut ids = Vec::new();
    let mut hashes = Vec::new();
    let mut sizes = Vec::new();
    let mut sources = Vec::new();
    for (mid, hash, message, len) in messages {
        let source = references.get(*mid).map(|row| row.0.to_string());
        if source.is_none() {
            native_archive_storage::validate_identity(&command, mid, message).map_err(|e| {
                eprintln!("{e}");
                StoreError::Invalid(
                    "Unsupported native archive adapter; see command/message diagnostic",
                )
            })?;
        }
        sources.push(source);
        ids.push((*mid).to_owned());
        hashes.push(hash.clone());
        sizes.push(
            i32::try_from(*len)
                .map_err(|_| StoreError::Invalid("Archive message too large"))?
                .to_string(),
        );
    }
    // RETURNING order is unspecified. Match each body by its validated unique
    // message ID, retaining input order for sequence allocation and dispatch.
    let sequences=tx.prepare("INSERT INTO archive_messages(command_id,message_id,fingerprint,sample_revision,
            captured_unix_ms,estimated_bytes,body_sequence)
        SELECT $1,mid,hash,$2,$3,bytes::integer,source::bigint FROM unnest($4::text[],$5::text[],$6::text[],$7::text[])
            WITH ORDINALITY AS batch(mid,hash,bytes,source,position) ORDER BY position
        RETURNING message_id,sequence")?
        .query_map(params![command,revision,captured,ids,hashes,sizes,sources],|r|Ok((r.get::<_,String>(0)?,r.get::<_,u64>(1)?)))?
        .collect::<pg::Result<BTreeMap<_,_>>>()?;
    let (ordered, rows) = archive_dispatch(messages, references, sequences)?;
    native_archive_storage::insert_batch(tx, &rows)?;
    for &(seq, message) in &rows {
        archive_facts::dispatch(tx, &command, seq, message)?;
    }
    Ok(ordered)
}

fn archive_dispatch<'a>(
    messages: &[(&str, String, &'a serde_json::Value, usize)],
    references: &BTreeMap<String, (u64, String, usize)>,
    mut sequences: BTreeMap<String, u64>,
) -> Result<(Vec<u64>, Vec<(u64, &'a serde_json::Value)>)> {
    let mut rows = Vec::new();
    let mut ordered = Vec::new();
    for (mid, _, message, _) in messages {
        let seq = sequences.remove(*mid).ok_or(StoreError::Internal)?;
        ordered.push(seq);
        if !references.contains_key(*mid) {
            rows.push((seq, *message));
        }
    }
    Ok((ordered, rows))
}

pub(super) fn update_archive_message(
    tx: &Transaction<'_>,
    sequence: u64,
    fingerprint: &str,
    message: &serde_json::Value,
    encoded_len: usize,
) -> Result<()> {
    let (command, message_id): (String, String) = tx.query_row(
        "SELECT command_id,message_id FROM archive_messages WHERE sequence=$1",
        [sequence],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    native_archive_storage::validate_identity(&command, &message_id, message).map_err(|e| {
        eprintln!("{e}");
        StoreError::Invalid("Unsupported native archive adapter; see command/message diagnostic")
    })?;
    tx.execute(
        "UPDATE archive_messages SET fingerprint=$2,estimated_bytes=$3,body_sequence=NULL
         WHERE sequence=$1",
        params![
            sequence,
            fingerprint,
            i32::try_from(encoded_len)
                .map_err(|_| StoreError::Invalid("Archive message too large"))?,
        ],
    )?;
    // A purge of the shared original also invalidates cached copies in the
    // same session. A correction of a link detaches just that link above.
    tx.execute(
        "UPDATE archive_messages SET fingerprint=$2,estimated_bytes=$3 WHERE body_sequence=$1",
        params![sequence, fingerprint, encoded_len],
    )?;
    native_archive_storage::save(tx, sequence, message)?;
    archive_facts::dispatch(tx, &command, sequence, message)
}

pub(super) fn archive_messages_by_sequences(
    db: &Connection,
    sequences: &[u64],
) -> Result<BTreeMap<u64, serde_json::Value>> {
    native_archive_storage::load(db, sequences)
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

pub(super) fn load_request_receipt(
    db: &Connection,
    id: RequestId,
    expected_fingerprint: &str,
    legacy: Option<&str>,
) -> Result<Option<serde_json::Value>> {
    if !request_receipt_applied(db, id, expected_fingerprint, legacy)? {
        return Ok(None);
    }
    Ok(Some(event_replay::request_value(db, &id.to_string())?))
}

pub(super) fn request_receipt_applied(
    db: &Connection,
    id: RequestId,
    expected_fingerprint: &str,
    legacy: Option<&str>,
) -> Result<bool> {
    let key = id.to_string();
    let fingerprint: Option<(String, bool)> = db
        .query_row(
            "SELECT fingerprint,legacy_knowledge_wire FROM requests WHERE id=$1",
            [&key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((fp, legacy_wire)) = fingerprint else {
        return Ok(false);
    };
    super::mutation::receipt_matches(&fp, expected_fingerprint, legacy, legacy_wire)?;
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

pub(super) fn update_request_receipt(
    tx: &Transaction<'_>,
    id: &str,
    response: &serde_json::Value,
) -> Result<()> {
    tx.atomic_journal_write(|tx| {
        let has_attachment = value_has_attachment(response);
        tx.execute(
            "UPDATE requests SET has_attachment=$2 WHERE id=$1",
            params![id, has_attachment],
        )?;
        event_replay::replace_request(tx, id, response)
    })
}

pub(super) fn load_request_value_by_str(db: &Connection, id: &str) -> Result<serde_json::Value> {
    event_replay::request_value(db, id)
}

// ============================================================================
// 5. Migration
// ============================================================================

#[path = "structured_storage/events.rs"]
mod events;
#[path = "structured_storage/questions.rs"]
mod questions;
pub(super) use events::event_payloads_by_sequences;
use events::extract_event_meta;
pub(super) use events::insert_event;
pub(super) use events::problem_from_event_row;
pub(super) use events::query_events;
pub(super) use events::update_event_payload;
pub(super) use questions::attach_question_receipt_times;
pub(super) use questions::list_questions_metadata;
pub(super) use questions::load_question;
#[cfg(test)]
use questions::metadata_preview;
pub(super) use questions::query_questions;
#[cfg(test)]
pub(super) use questions::read_question_state;
pub(super) use questions::runner_questions;
pub(super) use questions::{save_question, update_question};
