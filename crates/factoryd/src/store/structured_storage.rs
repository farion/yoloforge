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

fn insert_nodes_batch(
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

fn read_node(row: &pg::Row, offset: usize) -> pg::Result<FlatNode> {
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

const NODE_SELECT: &str = "node_id,parent_id,key_utf8,array_index,value_kind,bool_value,int_value,uint_value::text,float_value,text_utf8";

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

pub(super) fn question_state_str(state: QuestionState) -> &'static str {
    match state {
        QuestionState::Pending => "pending",
        QuestionState::AnswerQueued => "answer_queued",
        QuestionState::Answered => "answered",
        QuestionState::Rejected => "rejected",
        QuestionState::Unknown => "unknown",
    }
}

pub(super) fn read_question_state(raw: &str) -> pg::Result<QuestionState> {
    match raw {
        "pending" => Ok(QuestionState::Pending),
        "answer_queued" => Ok(QuestionState::AnswerQueued),
        "answered" => Ok(QuestionState::Answered),
        "rejected" => Ok(QuestionState::Rejected),
        "unknown" => Ok(QuestionState::Unknown),
        _ => Err(pg::Error::Conversion),
    }
}

fn question_kind_str(kind: QuestionKind) -> &'static str {
    match kind {
        QuestionKind::Form => "form",
        QuestionKind::Permission => "permission",
    }
}

fn read_question_kind(raw: &str) -> pg::Result<QuestionKind> {
    match raw {
        "form" => Ok(QuestionKind::Form),
        "permission" => Ok(QuestionKind::Permission),
        _ => Err(pg::Error::Conversion),
    }
}

pub(super) fn save_question(tx: &Transaction<'_>, q: &Question) -> Result<()> {
    let key = q.id.to_string();
    let payload = &q.external.payload;
    let title = payload.get("title").and_then(|v| v.as_str());
    let description = payload.get("description").and_then(|v| v.as_str());
    let first_field_title = payload.pointer("/fields/0/title").and_then(|v| v.as_str());
    let first_header = payload.pointer("/questions/0/header").and_then(|v| v.as_str());
    let first_question = payload.pointer("/questions/0/question").and_then(|v| v.as_str());
    let clarification_ticket_id = payload.get("ticket_id").and_then(|v| v.as_str());
    let clarification_source_command = payload.get("source_command_id").and_then(|v| v.as_str());
    let clarification_stage = payload.get("stage").and_then(|v| v.as_str());
    let clarification_answer = q.answer.as_ref().and_then(|a| a.get("response")).and_then(|v| v.as_str());
    let permission_action = payload.get("action").and_then(|v| v.as_str());
    let answer_decision = q.answer.as_ref().and_then(|a| a.get("decision")).and_then(|v| v.as_str());
    let direct_intent = factory_protocol::directs::DirectIntent::from_permission(&q.external);
    let has_attachment = value_has_attachment(payload)
        || q.answer.as_ref().is_some_and(value_has_attachment);

    tx.execute(
        "INSERT INTO questions(id,command_id,kind,external_id,session_id,revision,state,answer_request,
            orchestration_note,title,description,first_field_title,first_header,first_question,
            clarification_ticket_id,clarification_source_command,clarification_stage,clarification_answer,
            permission_action,answer_decision,direct_intent_title,direct_intent_prompt,direct_intent_enqueue,has_attachment)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24)
         ON CONFLICT(id) DO UPDATE SET session_id=EXCLUDED.session_id,revision=EXCLUDED.revision,
            state=EXCLUDED.state,answer_request=EXCLUDED.answer_request,
            orchestration_note=EXCLUDED.orchestration_note,title=EXCLUDED.title,
            description=EXCLUDED.description,first_field_title=EXCLUDED.first_field_title,
            first_header=EXCLUDED.first_header,first_question=EXCLUDED.first_question,
            clarification_ticket_id=EXCLUDED.clarification_ticket_id,
            clarification_source_command=EXCLUDED.clarification_source_command,
            clarification_stage=EXCLUDED.clarification_stage,
            clarification_answer=EXCLUDED.clarification_answer,
            permission_action=EXCLUDED.permission_action,
            answer_decision=EXCLUDED.answer_decision,
            direct_intent_title=EXCLUDED.direct_intent_title,
            direct_intent_prompt=EXCLUDED.direct_intent_prompt,
            direct_intent_enqueue=EXCLUDED.direct_intent_enqueue,
            has_attachment=EXCLUDED.has_attachment",
        params![
            key,
            q.command_id.to_string(),
            question_kind_str(q.external.kind),
            q.external.external_id,
            q.session_id,
            q.update_seq.0,
            question_state_str(q.state),
            q.answer_request.map(|r| r.to_string()),
            q.orchestration_note,
            title,
            description,
            first_field_title,
            first_header,
            first_question,
            clarification_ticket_id,
            clarification_source_command,
            clarification_stage,
            clarification_answer,
            permission_action,
            answer_decision,
            direct_intent.as_ref().map(|d| d.title.clone()),
            direct_intent.as_ref().map(|d| d.prompt.clone()),
            direct_intent.as_ref().map(|d| d.enqueue),
            has_attachment,
        ],
    )?;
    tx.execute("DELETE FROM question_payload_nodes WHERE question_id=$1", [&key])?;
    let payload_rows: Vec<(String, FlatNode)> = flatten_value(payload)
        .into_iter()
        .map(|n| (key.clone(), n))
        .collect();
    insert_nodes_batch(tx, "question_payload_nodes", "question_id", "text", &payload_rows)?;

    tx.execute("DELETE FROM question_answer_nodes WHERE question_id=$1", [&key])?;
    if let Some(answer) = &q.answer {
        let answer_rows: Vec<(String, FlatNode)> = flatten_value(answer)
            .into_iter()
            .map(|n| (key.clone(), n))
            .collect();
        insert_nodes_batch(tx, "question_answer_nodes", "question_id", "text", &answer_rows)?;
    }
    Ok(())
}

pub(super) fn query_questions(db: &Connection, sql: &str, values: impl pg::Params) -> Result<Vec<Question>> {
    let mut stmt = db.prepare(sql)?;
    let mut items = stmt.query_map(values, |r| {
        let rev: String = r.get("revision")?;
        Ok(Question {
            id: r.get::<_, String>("id")?.parse().map_err(|_| pg::Error::Conversion)?,
            command_id: r.get::<_, String>("command_id")?.parse().map_err(|_| pg::Error::Conversion)?,
            session_id: r.get("session_id")?,
            update_seq: Revision(rev.parse().map_err(|_| pg::Error::Conversion)?),
            external: ExternalQuestion {
                external_id: r.get("external_id")?,
                kind: read_question_kind(&r.get::<_, String>("kind")?)?,
                payload: serde_json::Value::Null,
            },
            state: read_question_state(&r.get::<_, String>("state")?)?,
            answer: None,
            answer_request: r.get::<_, Option<String>>("answer_request")?
                .map(|s| s.parse().map_err(|_| pg::Error::Conversion)).transpose()?,
            orchestration_note: r.get("orchestration_note")?,
        })
    })?.collect::<pg::Result<Vec<_>>>()?;
    if items.is_empty() {
        return Ok(items);
    }
    let ids = items.iter().map(|q| q.id.to_string()).collect::<Vec<_>>();
    let mut idx = BTreeMap::new();
    for (i, q) in items.iter().enumerate() { idx.insert(q.id.to_string(), i); }

    let mut payloads: BTreeMap<String, Vec<FlatNode>> = BTreeMap::new();
    let mut stmt = db.prepare(&format!(
        "SELECT question_id,{NODE_SELECT} FROM question_payload_nodes
         WHERE question_id=ANY($1::text[]) ORDER BY question_id,node_id"
    ))?;
    for row in stmt.query_map([ids.clone()], |r| Ok((r.get::<_, String>(0)?, read_node(r, 1)?)))? {
        let (qid, node) = row?;
        payloads.entry(qid).or_default().push(node);
    }
    for (qid, nodes) in payloads {
        if let Some(&i) = idx.get(&qid) {
            items[i].external.payload = unflatten_nodes(&nodes)?;
        }
    }

    let mut answers: BTreeMap<String, Vec<FlatNode>> = BTreeMap::new();
    let mut stmt = db.prepare(&format!(
        "SELECT question_id,{NODE_SELECT} FROM question_answer_nodes
         WHERE question_id=ANY($1::text[]) ORDER BY question_id,node_id"
    ))?;
    for row in stmt.query_map([ids], |r| Ok((r.get::<_, String>(0)?, read_node(r, 1)?)))? {
        let (qid, node) = row?;
        answers.entry(qid).or_default().push(node);
    }
    for (qid, nodes) in answers {
        if let Some(&i) = idx.get(&qid) {
            items[i].answer = Some(unflatten_nodes(&nodes)?);
        }
    }
    Ok(items)
}

pub(super) const QUESTION_HEADER_COLS: &str = "q.id,q.command_id,q.session_id,q.revision::text AS revision,
    q.kind,q.external_id,q.state,q.answer_request,q.orchestration_note";

pub(super) fn load_question(db: &Connection, id: QuestionId) -> Result<Question> {
    query_questions(
        db,
        &format!("SELECT {QUESTION_HEADER_COLS} FROM questions q WHERE q.id=$1"),
        [id.to_string()],
    )?.pop().ok_or(StoreError::NotFound)
}

pub(super) fn list_questions_metadata(db: &Connection, sql: &str, values: impl pg::Params) -> Result<Vec<Question>> {
    let mut stmt = db.prepare(sql)?;
    Ok(stmt.query_map(values, |r| {
        let rev: String = r.get("revision")?;
        let note: String = r.get("orchestration_note")?;
        let header: String = r.get::<_, Option<String>>("first_header")?.unwrap_or_default();
        let question: String = r.get::<_, Option<String>>("first_question")?.unwrap_or_default();
        Ok(Question {
            id: r.get::<_, String>("id")?.parse().map_err(|_| pg::Error::Conversion)?,
            command_id: r.get::<_, String>("command_id")?.parse().map_err(|_| pg::Error::Conversion)?,
            session_id: r.get("session_id")?,
            update_seq: Revision(rev.parse().map_err(|_| pg::Error::Conversion)?),
            state: read_question_state(&r.get::<_, String>("state")?)?,
            answer: None,
            answer_request: r.get::<_, Option<String>>("answer_request")?
                .map(|s| s.parse().map_err(|_| pg::Error::Conversion)).transpose()?,
            orchestration_note: note.chars().take(160).collect(),
            external: ExternalQuestion {
                external_id: r.get("external_id")?,
                kind: read_question_kind(&r.get::<_, String>("kind")?)?,
                payload: serde_json::json!({
                    "questions": [{
                        "header": header.chars().take(160).collect::<String>(),
                        "question": question.chars().take(320).collect::<String>(),
                    }]
                }),
            },
        })
    })?.collect::<pg::Result<Vec<_>>>()?)
}

// ============================================================================
// 2. Native Archive Messages
// ============================================================================

struct ArchiveMeta {
    estimated_bytes: i32,
    message_type: Option<String>,
    created_ms: Option<i64>,
    completed: bool,
    provider_id: Option<String>,
    model_id: Option<String>,
    cost_usd: Option<f64>,
    tokens: Option<TokenUsage>,
    location_switched: bool,
    has_inline_attachment: bool,
    file_refs: Vec<(String, String, String)>,
}

fn extract_archive_meta(message: &serde_json::Value, byte_len: usize) -> ArchiveMeta {
    let message_type = message.get("type").and_then(|v| v.as_str()).map(str::to_owned);
    let created_ms = message.pointer("/time/created").and_then(|v| v.as_i64());
    let completed = message
        .pointer("/time/completed")
        .is_some_and(|v| v.as_i64().is_some() || v.as_u64().is_some());
    let provider_id = message.pointer("/model/providerID").and_then(|v| v.as_str()).map(str::to_owned);
    let model_id = message.pointer("/model/id").and_then(|v| v.as_str()).map(str::to_owned);
    let cost_usd = message
        .get("cost")
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite() && *v >= 0.0);
    let tokens = message
        .get("tokens")
        .and_then(|v| serde_json::from_value::<TokenUsage>(v.clone()).ok());
    let prev_dir = message.pointer("/previous/location/directory").filter(|v| !v.is_null());
    let location_switched = message_type.as_deref() == Some("location-switched")
        && prev_dir.is_some()
        && message.pointer("/location/directory") != prev_dir;
    let has_inline_attachment = value_has_attachment(message);
    let file_refs = archive_file_references(message);
    ArchiveMeta {
        estimated_bytes: i32::try_from(byte_len).unwrap_or(i32::MAX),
        message_type,
        created_ms,
        completed,
        provider_id,
        model_id,
        cost_usd,
        tokens,
        location_switched,
        has_inline_attachment,
        file_refs,
    }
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
    let m = extract_archive_meta(message, encoded_len);
    let tok = m.tokens.as_ref();
    let seq: u64 = tx.query_row(
        "INSERT INTO archive_messages(command_id,message_id,fingerprint,sample_revision,captured_unix_ms,
            estimated_bytes,message_type,created_ms,completed,provider_id,model_id,cost_usd,
            tokens_present,tokens_input,tokens_output,tokens_reasoning,tokens_cache_read,tokens_cache_write,
            location_switched,has_inline_attachment)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20)
         RETURNING sequence",
        params![
            command_id.to_string(),
            message_id,
            fingerprint,
            sample_revision,
            captured_unix_ms,
            m.estimated_bytes,
            m.message_type,
            m.created_ms,
            m.completed,
            m.provider_id,
            m.model_id,
            m.cost_usd,
            tok.is_some(),
            tok.map(|t| t.input),
            tok.map(|t| t.output),
            tok.map(|t| t.reasoning),
            tok.map(|t| t.cache.read),
            tok.map(|t| t.cache.write),
            m.location_switched,
            m.has_inline_attachment,
        ],
        |r| r.get(0),
    )?;
    for (pos, (uri, name, mime)) in m.file_refs.iter().enumerate() {
        tx.execute(
            "INSERT INTO archive_message_file_refs(sequence,position,uri,name,mime) VALUES($1,$2,$3,$4,$5)",
            params![seq, pos as i32, uri, name, mime],
        )?;
    }
    let owner = seq.to_string();
    let node_rows: Vec<(String, FlatNode)> = flatten_value(message)
        .into_iter()
        .map(|n| (owner.clone(), n))
        .collect();
    insert_nodes_batch(tx, "archive_message_nodes", "sequence", "bigint", &node_rows)?;
    Ok(seq)
}

pub(super) fn update_archive_message(
    tx: &Transaction<'_>,
    sequence: u64,
    fingerprint: &str,
    message: &serde_json::Value,
    encoded_len: usize,
) -> Result<()> {
    let m = extract_archive_meta(message, encoded_len);
    let tok = m.tokens.as_ref();
    tx.execute(
        "UPDATE archive_messages SET fingerprint=$2,estimated_bytes=$3,message_type=$4,created_ms=$5,
            completed=$6,provider_id=$7,model_id=$8,cost_usd=$9,tokens_present=$10,tokens_input=$11,
            tokens_output=$12,tokens_reasoning=$13,tokens_cache_read=$14,tokens_cache_write=$15,
            location_switched=$16,has_inline_attachment=$17
         WHERE sequence=$1",
        params![
            sequence, fingerprint, m.estimated_bytes, m.message_type, m.created_ms, m.completed,
            m.provider_id, m.model_id, m.cost_usd, tok.is_some(), tok.map(|t| t.input),
            tok.map(|t| t.output), tok.map(|t| t.reasoning), tok.map(|t| t.cache.read),
            tok.map(|t| t.cache.write), m.location_switched, m.has_inline_attachment,
        ],
    )?;
    tx.execute("DELETE FROM archive_message_file_refs WHERE sequence=$1", [sequence])?;
    for (pos, (uri, name, mime)) in m.file_refs.iter().enumerate() {
        tx.execute(
            "INSERT INTO archive_message_file_refs(sequence,position,uri,name,mime) VALUES($1,$2,$3,$4,$5)",
            params![sequence, pos as i32, uri, name, mime],
        )?;
    }
    tx.execute("DELETE FROM archive_message_nodes WHERE sequence=$1", [sequence])?;
    let owner = sequence.to_string();
    let node_rows: Vec<(String, FlatNode)> = flatten_value(message)
        .into_iter()
        .map(|n| (owner.clone(), n))
        .collect();
    insert_nodes_batch(tx, "archive_message_nodes", "sequence", "bigint", &node_rows)
}

pub(super) fn archive_messages_by_sequences(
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

fn extract_event_meta<'a>(kind: &str, value: &'a serde_json::Value) -> EventMeta<'a> {
    let project_id = value.get("project_id").or_else(|| value.get("project")).and_then(|v| v.as_str());
    let ticket_id = value
        .get("ticket_id")
        .and_then(|v| v.as_str())
        .or_else(|| value.get("project_id").and_then(|_| value.get("id")).and_then(|v| v.as_str()));
    let command_id = if matches!(kind, "command.created" | "command.updated") {
        value.get("id").and_then(|v| v.as_str())
    } else {
        value.get("command_id").or_else(|| value.get("execution_command")).and_then(|v| v.as_str())
    };
    let source_command_id = value
        .get("source_command_id")
        .or_else(|| value.get("target_command_id"))
        .and_then(|v| v.as_str());
    let reviewer_id = value.get("reviewer_id").and_then(|v| v.as_str());
    let previous_command_id = value.get("previous_command").and_then(|v| v.as_str());
    let previous_root_id = value.get("previous_root").and_then(|v| v.as_str());
    let retry_of_command_id = value.get("retry_of").and_then(|v| v.as_str());
    let requested_session_id = value.get("requested_session").and_then(|v| v.as_str());
    let entity_key = value.get("key").and_then(|v| v.as_str());
    let entity_state = value.get("state").or_else(|| value.get("status")).and_then(|v| v.as_str());
    let command_kind = value.get("kind").and_then(|v| v.as_str());
    let agent_role = value.pointer("/agent_spec/role").and_then(|v| v.as_str());
    let agent_phase = value.pointer("/agent_progress/phase").and_then(|v| v.as_str());
    let direct_merge = match agent_role {
        Some(role) if role == MERGER_ROLE => Some(
            value
                .pointer("/agent_spec/prompt")
                .and_then(|v| v.as_str())
                .and_then(|p| p.strip_prefix(DIRECT_MERGE_PREFIX))
                .is_some_and(|s| s.parse::<CommandId>().is_ok()),
        ),
        _ => None,
    };
    let action = value.get("action").and_then(|v| v.as_str());
    let outcome = value.get("outcome").and_then(|v| v.as_str());
    let reason = match kind {
        "task.routing" => value.get("routing_note").and_then(|v| v.as_str()),
        "command.created" | "command.updated" => value
            .pointer("/result/workspace_error")
            .or_else(|| value.pointer("/result/git_summary"))
            .and_then(|v| v.as_str()),
        _ => value.get("reason").or_else(|| value.get("blocker")).and_then(|v| v.as_str()),
    };
    let solution = value.get("solution").and_then(|v| v.as_str());
    let mcp_blocker_id = value.pointer("/mcp/id").and_then(|v| v.as_str());
    let mcp_blocker_optional = value.pointer("/mcp/optional").and_then(|v| v.as_bool());
    let bool_flag = match kind {
        "task.saved" => value.get("draft").and_then(|v| v.as_bool()),
        "task.retried" => value.get("fresh_session").and_then(|v| v.as_bool()),
        "publication.retry_queued" => value.get("merger").and_then(|v| v.as_bool()),
        "supervisor.evaluation" => value.get("resolved").and_then(|v| v.as_bool()),
        "scheduler.blocked" => value.get("missing_model").and_then(|v| v.as_bool()),
        _ => None,
    };
    let boot_machine = value.get("machine").and_then(|v| v.as_str());
    let boot_id = value.get("boot").and_then(|v| v.as_str());
    let has_attachment = value_has_attachment(value);
    let mut input_hashes = BTreeSet::new();
    collect_input_hashes(value, &mut input_hashes);
    EventMeta {
        project_id, ticket_id, command_id, source_command_id, reviewer_id, previous_command_id,
        previous_root_id, retry_of_command_id, requested_session_id, entity_key, entity_state,
        command_kind, agent_role, agent_phase, direct_merge, action, outcome, reason, solution,
        mcp_blocker_id, mcp_blocker_optional, bool_flag, boot_machine, boot_id, has_attachment, input_hashes,
    }
}

pub(super) fn insert_event(tx: &Connection, kind: &str, aggregate_id: &str, payload: &serde_json::Value) -> Result<u64> {
    let m = extract_event_meta(kind, payload);
    let seq: u64 = tx.query_row(
        "INSERT INTO events(kind,aggregate_id,created_unix_ms,project_id,ticket_id,command_id,
            source_command_id,reviewer_id,previous_command_id,previous_root_id,retry_of_command_id,
            requested_session_id,entity_key,entity_state,command_kind,agent_role,agent_phase,
            direct_merge,action,outcome,reason,solution,mcp_blocker_id,mcp_blocker_optional,
            bool_flag,boot_machine,boot_id,has_attachment,runner_id)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22,$23,$24,$25,$26,$27,$28,$29)
         RETURNING sequence",
        params![
            kind, aggregate_id, crate::unix_ms(), m.project_id, m.ticket_id, m.command_id,
            m.source_command_id, m.reviewer_id, m.previous_command_id, m.previous_root_id,
            m.retry_of_command_id, m.requested_session_id, m.entity_key, m.entity_state,
            m.command_kind, m.agent_role, m.agent_phase, m.direct_merge, m.action, m.outcome,
            m.reason, m.solution, m.mcp_blocker_id, m.mcp_blocker_optional, m.bool_flag,
            m.boot_machine, m.boot_id, m.has_attachment, payload.get("runner_id").and_then(|v| v.as_str()),
        ],
        |r| r.get(0),
    )?;
    for digest in &m.input_hashes {
        tx.execute(
            "INSERT INTO event_input_hashes(sequence,digest) VALUES($1,$2) ON CONFLICT DO NOTHING",
            params![seq, digest],
        )?;
    }
    let owner = seq.to_string();
    let node_rows: Vec<(String, FlatNode)> = flatten_value(payload)
        .into_iter()
        .map(|n| (owner.clone(), n))
        .collect();
    for chunk in node_rows.chunks(8192) {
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
        for (o, n) in chunk {
            owners.push(o.clone());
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
            "INSERT INTO event_nodes(sequence,node_id,parent_id,key_utf8,array_index,value_kind,
                bool_value,int_value,uint_value,float_value,text_utf8)
             SELECT u.o::bigint,u.nid,u.pid,
                CASE WHEN u.kh IS NULL THEN NULL ELSE decode(u.kh,'hex') END,
                u.ai,u.vk,u.bv,u.iv,u.uv,u.fv,
                CASE WHEN u.th IS NULL THEN NULL ELSE decode(u.th,'hex') END
             FROM unnest(
                $1::text[],$2::int[],$3::int[],$4::text[],$5::int[],
                $6::text[],$7::boolean[],$8::bigint[],$9::numeric[],
                $10::double precision[],$11::text[]
             ) AS u(o,nid,pid,kh,ai,vk,bv,iv,uv,fv,th)",
            params![owners, node_ids, parent_ids, keys_hex, array_idxs, kinds, bools, ints, uints, floats, texts_hex],
        )?;
    }
    Ok(seq)
}

pub(super) fn event_payloads_by_sequences(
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
        "SELECT sequence,{NODE_SELECT} FROM event_nodes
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

pub(super) fn query_events(db: &Connection, sql: &str, values: impl pg::Params) -> Result<Vec<FactoryEvent>> {
    let mut stmt = db.prepare(sql)?;
    let headers = stmt.query_map(values, |r| {
        Ok((
            r.get::<_, u64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, u64>(3)?,
        ))
    })?.collect::<pg::Result<Vec<_>>>()?;
    let seqs: Vec<u64> = headers.iter().map(|(s, _, _, _)| *s).collect();
    let mut payloads = event_payloads_by_sequences(db, &seqs)?;
    headers
        .into_iter()
        .map(|(sequence, kind, aggregate_id, created_unix_ms)| {
            Ok(FactoryEvent {
                sequence,
                kind,
                aggregate_id,
                created_unix_ms,
                payload: payloads.remove(&sequence).ok_or(StoreError::Internal)?,
            })
        })
        .collect()
}

pub(super) fn update_event_payload(tx: &Transaction<'_>, sequence: u64, kind: &str, payload: &serde_json::Value) -> Result<()> {
    let m = extract_event_meta(kind, payload);
    tx.execute("UPDATE events SET has_attachment=$2 WHERE sequence=$1", params![sequence, m.has_attachment])?;
    tx.execute("DELETE FROM event_nodes WHERE sequence=$1", [sequence])?;
    let owner = sequence.to_string();
    let node_rows: Vec<(String, FlatNode)> = flatten_value(payload)
        .into_iter()
        .map(|n| (owner.clone(), n))
        .collect();
    insert_nodes_batch(tx, "event_nodes", "sequence", "bigint", &node_rows)
}

pub(super) fn problem_from_event_row(row: &pg::Row) -> pg::Result<IntentProblem> {
    let solution = match row.get::<_, Option<String>>("solution")?.as_deref() {
        None => None,
        Some("reassign_session") => Some(IntentSolution::ReassignSession),
        Some("retry_workspace") => Some(IntentSolution::RetryWorkspace),
        Some(other) => Some(serde_json::from_value(serde_json::Value::String(other.to_owned())).map_err(|_| pg::Error::Conversion)?),
    };
    let mcp = match row.get::<_, Option<String>>("mcp_blocker_id")? {
        Some(id) => Some(McpBlocker {
            id,
            optional: row.get::<_, Option<bool>>("mcp_blocker_optional")?.unwrap_or(false),
        }),
        None => None,
    };
    Ok(IntentProblem {
        ticket_id: row.get::<_, String>("ticket_id")?.parse().map_err(|_| pg::Error::Conversion)?,
        command_id: row.get::<_, String>("command_id")?.parse().map_err(|_| pg::Error::Conversion)?,
        reason: row.get::<_, Option<String>>("reason")?.unwrap_or_default(),
        solution,
        mcp,
    })
}

// ============================================================================
// 4. Request Receipts
// ============================================================================

pub(super) fn load_request_receipt(db: &Connection, id: RequestId) -> Result<Option<(String, serde_json::Value)>> {
    let key = id.to_string();
    let fingerprint: Option<String> = db
        .query_row("SELECT fingerprint FROM requests WHERE id=$1", [&key], |r| r.get(0))
        .optional()?;
    let Some(fp) = fingerprint else { return Ok(None); };
    let mut stmt = db.prepare(&format!(
        "SELECT {NODE_SELECT} FROM request_nodes WHERE request_id=$1 ORDER BY node_id"
    ))?;
    let nodes = stmt.query_map([&key], |r| read_node(r, 0))?.collect::<pg::Result<Vec<_>>>()?;
    Ok(Some((fp, unflatten_nodes(&nodes)?)))
}

pub(super) fn insert_request_receipt(
    tx: &Transaction<'_>,
    id: RequestId,
    fingerprint: &str,
    response: &serde_json::Value,
) -> Result<()> {
    let key = id.to_string();
    let has_attachment = value_has_attachment(response);
    tx.execute(
        "INSERT INTO requests(id,fingerprint,has_attachment) VALUES($1,$2,$3)",
        params![key, fingerprint, has_attachment],
    )?;
    let mut scopes = BTreeSet::new();
    collect_scope_ids(response, &mut scopes);
    for scope in scopes {
        tx.execute(
            "INSERT INTO request_scopes(request_id,scope_id) VALUES($1,$2) ON CONFLICT DO NOTHING",
            params![key, scope],
        )?;
    }
    let node_rows: Vec<(String, FlatNode)> = flatten_value(response)
        .into_iter()
        .map(|n| (key.clone(), n))
        .collect();
    insert_nodes_batch(tx, "request_nodes", "request_id", "text", &node_rows)
}

pub(super) fn update_request_receipt(tx: &Transaction<'_>, id: &str, response: &serde_json::Value) -> Result<()> {
    let has_attachment = value_has_attachment(response);
    tx.execute("UPDATE requests SET has_attachment=$2 WHERE id=$1", params![id, has_attachment])?;
    tx.execute("DELETE FROM request_nodes WHERE request_id=$1", [id])?;
    let owner = id.to_owned();
    let node_rows: Vec<(String, FlatNode)> = flatten_value(response)
        .into_iter()
        .map(|n| (owner.clone(), n))
        .collect();
    insert_nodes_batch(tx, "request_nodes", "request_id", "text", &node_rows)
}

pub(super) fn load_request_value_by_str(db: &Connection, id: &str) -> Result<serde_json::Value> {
    let mut stmt = db.prepare(&format!(
        "SELECT {NODE_SELECT} FROM request_nodes WHERE request_id=$1 ORDER BY node_id"
    ))?;
    let nodes = stmt.query_map([id], |r| read_node(r, 0))?.collect::<pg::Result<Vec<_>>>()?;
    unflatten_nodes(&nodes)
}

// ============================================================================
// 5. Migration
// ============================================================================

pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_structured_values.sql"))?;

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

    // 2. Archive messages (batched UNNEST)
    {
        let mut after = 0u64;
        loop {
            let mut stmt = tx.prepare(
                "SELECT sequence,data FROM archive_messages WHERE sequence>$1 ORDER BY sequence LIMIT 16",
            )?;
            let rows = stmt
                .query_map([after], |r| Ok((r.get::<_, u64>(0)?, r.get::<_, String>(1)?)))?
                .collect::<pg::Result<Vec<_>>>()?;
            if rows.is_empty() { break; }
            let mut all_nodes = Vec::new();
            for (seq, raw) in rows {
                let val: serde_json::Value = serde_json::from_str(&raw)?;
                let m = extract_archive_meta(&val, raw.len());
                let tok = m.tokens.as_ref();
                tx.execute(
                    "UPDATE archive_messages SET estimated_bytes=$2,message_type=$3,created_ms=$4,
                        completed=$5,provider_id=$6,model_id=$7,cost_usd=$8,tokens_present=$9,
                        tokens_input=$10,tokens_output=$11,tokens_reasoning=$12,tokens_cache_read=$13,
                        tokens_cache_write=$14,location_switched=$15,has_inline_attachment=$16
                     WHERE sequence=$1",
                    params![
                        seq, m.estimated_bytes, m.message_type, m.created_ms, m.completed,
                        m.provider_id, m.model_id, m.cost_usd, tok.is_some(),
                        tok.map(|t| t.input), tok.map(|t| t.output), tok.map(|t| t.reasoning),
                        tok.map(|t| t.cache.read), tok.map(|t| t.cache.write),
                        m.location_switched, m.has_inline_attachment,
                    ],
                )?;
                for (pos, (uri, name, mime)) in m.file_refs.iter().enumerate() {
                    tx.execute(
                        "INSERT INTO archive_message_file_refs(sequence,position,uri,name,mime) VALUES($1,$2,$3,$4,$5)",
                        params![seq, pos as i32, uri, name, mime],
                    )?;
                }
                let owner = seq.to_string();
                for n in flatten_value(&val) {
                    all_nodes.push((owner.clone(), n));
                }
                after = seq;
            }
            insert_nodes_batch(tx, "archive_message_nodes", "sequence", "bigint", &all_nodes)
                .map_err(|e| anyhow::anyhow!("Archive nodes: {e:?}"))?;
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
            ALTER COLUMN estimated_bytes SET NOT NULL, ALTER COLUMN completed SET NOT NULL,
            ALTER COLUMN tokens_present SET NOT NULL, ALTER COLUMN location_switched SET NOT NULL,
            ALTER COLUMN has_inline_attachment SET NOT NULL;
        ALTER TABLE events DROP COLUMN payload,
            ALTER COLUMN has_attachment SET NOT NULL;
        ALTER TABLE requests DROP COLUMN response,
            ALTER COLUMN has_attachment SET NOT NULL;
    ")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn stateless_node_batches_bound_bytes_and_preserve_oversized_scalars() {
        let value=serde_json::json!({"native":"x".repeat(300_000)});
        let rows=(0..100).flat_map(|id|super::flatten_value(&value).into_iter()
            .map(move |node|(id.to_string(),node))).collect::<Vec<_>>();
        let mut rest=rows.as_slice();
        let mut visited=0;
        while !rest.is_empty() {
            let count=super::node_batch_len(rest);
            assert!(count>0&&count<=256);
            let (batch,next)=rest.split_at(count);
            let bytes=batch.iter().map(|(_,n)|n.text_utf8.as_ref().map_or(0,|v|v.len()*2)).sum::<usize>();
            assert!(bytes<=1_048_576);
            visited+=count;
            rest=next;
        }
        assert_eq!(visited,rows.len());
        let huge=super::flatten_value(&serde_json::json!("z".repeat(3_604_839)));
        let scalar=vec![("event".to_owned(),huge[0].clone()),("other".to_owned(),huge[0].clone())];
        assert_eq!(super::node_batch_len(&scalar),1);
        assert_eq!(scalar[0].1.text_utf8.as_ref().unwrap().len(),3_604_839);
    }
    use super::*;

    #[test]
    fn stateless_structured_tree_round_trips_scalars_nuls_exact_u64_and_nested_collections() {
        let complex = serde_json::json!({
            "id": "msg_1",
            "type": "assistant",
            "null_field": null,
            "bool_true": true,
            "bool_false": false,
            "signed_min": i64::MIN,
            "unsigned_max": u64::MAX,
            "float_val": 0.012345,
            "nul_text": "Original\0λ\\u0000🦀",
            "empty_array": [],
            "empty_object": {},
            "content": [
                {"type": "text", "text": "First"},
                {"type": "tool", "name": "read", "state": {"status": "completed", "input": {"offset": 1, "paths": ["a", "b"]}}}
            ]
        });
        let nodes = flatten_value(&complex);
        assert_eq!(unflatten_nodes(&nodes).unwrap(), complex);
        assert!(!value_has_attachment(&complex));
        let with_att = serde_json::json!({"files": [{"name": "a.png", "mime": "image/png", "data": "eA=="}]});
        assert!(value_has_attachment(&with_att));
    }
}
