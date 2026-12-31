//! Versioned OpenCode envelope with schema-independent relational tool payloads.
//!
//! JSON is a transport representation only. The public layout describes fixed
//! domain columns/relations shared by the Factory and Runner SQL adapters.
//! Root `id` is supplied by the owning message header, not duplicated in TABLES.
//! The owner stores its presence separately (`native_id_present` in Factory),
//! because legacy internal captures can omit the native identity.
//! Unknown envelope fields never disappear. Tool names, arguments, results,
//! tool metadata and native message metadata are open and preserved as typed
//! relational value rows, without per-tool or per-plugin adapters.
//!
//! Coverage boundary: the published V2 API leaves `Session.Message.Native`
//! open. A read-only rs9tm schema-72 census confirms five native text attributes:
//! itemId, responseId, serviceTier, phase, reasoningEncryptedContent. These have
//! fixed columns at message/content-part level, preserving absent/null/empty
//! shapes and exact string bytes. Any other `native` shape (e.g. Claude Agent's
//! rateLimit or messageID) is kept whole in open typed value rows instead.
//! Fixtures contain synthetic values, never captured provider reasoning.
use serde_json::Value;
use std::fmt;

pub const ADAPTER_VERSION: u16 = 1;

#[derive(Clone, Copy, Debug)]
pub enum ArchiveKind {
    Text,
    Number,
    NumberText,
    Bool,
    Object,
    ObjectText,
    ObjectNumber,
    Array,
}
#[derive(Debug)]
pub struct ArchiveColumn {
    pub path: &'static [&'static str],
    pub name: &'static str,
    pub kind: ArchiveKind,
}

impl ArchiveColumn {
    const fn new(path: &'static [&'static str], name: &'static str, kind: ArchiveKind) -> Self {
        Self { path, name, kind }
    }
}

#[derive(Debug)]
pub struct ArchiveTable {
    pub name: &'static str,
    pub parent: Option<usize>,
    pub path: &'static [&'static str],
    pub positions: &'static [&'static str],
    pub columns: &'static [ArchiveColumn],
}
mod legacy_schema;
mod schema;
mod tool_payload;
/// Migration metadata only; never used to validate or store new tool calls.
pub use legacy_schema::TABLES as LEGACY_TABLES;
/// Number-bearing kinds use these ordered scalar slots. `negative_zero` is
/// nullable and may only be true alongside a real zero. It is not a second
/// numeric variant; it restores IEEE-754's sign on engines which normalize -0.
pub use schema::{NUMBER_SLOTS, TABLES};

#[derive(Debug, Clone)]
pub struct AdapterError(pub String);
impl fmt::Display for AdapterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for AdapterError {}

#[derive(Clone, Debug)]
pub struct NativeArchiveMessage(Value);
impl NativeArchiveMessage {
    pub fn from_wire(value: &Value) -> Result<Self, AdapterError> {
        Self::storage_from_wire(value)?;
        Ok(Self(value.clone()))
    }
    /// Validate and encode once for relational writers that do not need an
    /// additional owned copy of the complete original message.
    pub fn storage_from_wire(value: &Value) -> Result<Value, AdapterError> {
        for field in [tool_payload::NATIVE_FIELD, tool_payload::METADATA_FIELD] {
            if value.get(field).is_some() {
                return Err(missing(&format!("message.{field}"), "field"));
            }
        }
        let stored = tool_payload::encode(value);
        validate_record(0, &stored, "message")?;
        if let Some(kind) = value.get("type").and_then(Value::as_str) {
            if ![
                "agent-switched",
                "model-switched",
                "location-switched",
                "user",
                "synthetic",
                "system",
                "skill",
                "shell",
                "assistant",
                "compaction",
                "idle",
                crate::PUBLICATION_ARCHIVE_TYPE,
                crate::conversation_order::BODY_REFERENCE,
            ]
            .contains(&kind)
            {
                return Err(missing("message.type", kind));
            }
        }
        for collection in ["content", "parts"] {
            for (i, part) in value
                .get(collection)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .enumerate()
            {
                let path = format!("message.{collection}[{i}]");
                match part.get("type").and_then(Value::as_str) {
                    Some("text" | "reasoning" | "file") => {}
                    None if part.get("text").is_some_and(Value::is_string) => {}
                    // Legacy Factory captures identify a file by the typed
                    // URI/MIME pair, without synthesizing a native type tag.
                    None if part.get("uri").is_some_and(Value::is_string)
                        && part.get("mime").is_some_and(Value::is_string) => {}
                    Some("tool") => validate_tool(part, &path)?,
                    other => return Err(missing(&path, &format!("content variant {other:?}"))),
                }
            }
        }
        Ok(stored)
    }
    pub fn as_wire(&self) -> &Value {
        &self.0
    }
    pub fn into_wire(self) -> Value {
        self.0
    }
    pub fn adapter_version(&self) -> u16 {
        ADAPTER_VERSION
    }
    /// Internal relational representation. Never send this instead of native wire data.
    pub fn to_storage(&self) -> Value {
        tool_payload::encode(&self.0)
    }
    pub fn from_storage(value: &Value) -> Result<Self, AdapterError> {
        let wire = tool_payload::decode(value)?;
        Self::storage_from_wire(&wire)?;
        Ok(Self(wire))
    }
}

fn missing(path: &str, adapter: &str) -> AdapterError {
    AdapterError(format!(
        "native archive v{ADAPTER_VERSION}: missing adapter for {adapter} at {path}"
    ))
}

fn at<'a>(mut value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    for key in path {
        value = value.get(*key)?;
    }
    Some(value)
}

fn validate_record(index: usize, value: &Value, path: &str) -> Result<(), AdapterError> {
    let table = &TABLES[index];
    if table.columns.first().is_some_and(|c| c.path.is_empty()) {
        validate_cell(&table.columns[0], value, path)?;
        for (child_index, child) in TABLES
            .iter()
            .enumerate()
            .filter(|(_, t)| t.parent == Some(index))
        {
            if let Some(items) = at(value, child.path).and_then(Value::as_array) {
                for (position, item) in items.iter().enumerate() {
                    validate_record(child_index, item, &format!("{path}[{position}]"))?;
                }
            }
        }
        return Ok(());
    }
    if !value.is_object() {
        return Err(missing(path, "object"));
    }
    // Walk only objects inside this domain row. Collection elements are checked
    // using their own closed domain relation, never an arbitrary recursive tree.
    fn keys(
        table: &ArchiveTable,
        value: &Value,
        prefix: &mut Vec<String>,
        path: &str,
    ) -> Result<(), AdapterError> {
        if let Some(map) = value.as_object() {
            for (key, value) in map {
                if prefix.is_empty() && table.parent.is_none() && key == "id" {
                    if !value.is_string() {
                        return Err(missing(path, "message identity"));
                    }
                    continue;
                }
                prefix.push(key.clone());
                let column = table
                    .columns
                    .iter()
                    .find(|c| c.path.iter().copied().eq(prefix.iter().map(String::as_str)))
                    .ok_or_else(|| missing(&format!("{path}.{}", prefix.join(".")), "field"))?;
                validate_cell(column, value, &format!("{path}.{}", prefix.join(".")))?;
                if matches!(
                    column.kind,
                    ArchiveKind::Object | ArchiveKind::ObjectText | ArchiveKind::ObjectNumber
                ) && value.is_object()
                {
                    keys(table, value, prefix, path)?;
                }
                prefix.pop();
            }
        }
        Ok(())
    }
    keys(table, value, &mut vec![], path)?;
    for (child_index, child) in TABLES
        .iter()
        .enumerate()
        .filter(|(_, t)| t.parent == Some(index))
    {
        if let Some(items) = at(value, child.path).and_then(Value::as_array) {
            for (position, item) in items.iter().enumerate() {
                validate_record(
                    child_index,
                    item,
                    &format!("{path}.{}[{position}]", child.path.join(".")),
                )?;
            }
        }
    }
    Ok(())
}

fn validate_cell(column: &ArchiveColumn, value: &Value, path: &str) -> Result<(), AdapterError> {
    use ArchiveKind::*;
    if value.is_null() {
        return Ok(());
    }
    let valid = match column.kind {
        Text => value.is_string(),
        Number => value.is_number(),
        NumberText => value.is_number() || value.is_string(),
        Bool => value.is_boolean(),
        Object => value.is_object(),
        Array => value.is_array(),
        ObjectText => value.is_object() || value.is_string(),
        ObjectNumber => value.is_object() || value.is_number(),
    };
    if valid {
        Ok(())
    } else {
        Err(missing(path, &format!("{:?}", column.kind)))
    }
}

fn validate_tool(part: &Value, path: &str) -> Result<(), AdapterError> {
    part.get("name")
        .or_else(|| part.get("tool"))
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .ok_or_else(|| missing(path, "tool name"))?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/native_archive/tests.rs"]
mod tests;
