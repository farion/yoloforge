//! Remove attachment payloads, never ordinary prompt/tool text. Scope is supplied by the caller.
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const DELETED_INPUTS_KEY: &str = "__yoloforge_deleted_inputs_v1";

fn descriptor(value: &Value) -> Option<Value> {
    descriptor_object(value.as_object()?)
}

fn descriptor_object(value: &serde_json::Map<String, Value>) -> Option<Value> {
    let mime = value
        .get("mime")
        .or_else(|| value.get("mimeType"))
        .or_else(|| value.get("mediaType"));
    let data = value
        .get("data")
        .and_then(Value::as_str)
        .filter(|_| mime.is_some_and(Value::is_string))
        .or_else(|| {
            value
                .get("uri")?
                .as_str()?
                .strip_prefix("data:")?
                .split_once(";base64,")
                .map(|(_, data)| data)
        })?;
    if data.is_empty() {
        return None;
    }
    let bytes = STANDARD.decode(data).ok();
    Some(json!({
        "name": value.get("name"), "mime": mime, "status": "deleted",
        "sha256": bytes.as_ref().map(|bytes| format!("{:x}", Sha256::digest(bytes))),
        "bytes": bytes.as_ref().map(Vec::len),
    }))
}

/// Idempotent. Typed file/image arrays become empty, with non-payload audit metadata beside them.
pub fn redact_input_attachments(value: &mut Value) -> usize {
    match value {
        Value::String(text) if text.starts_with("data:") && text.contains(";base64,") => {
            let metadata =
                descriptor(&json!({"uri": text})).unwrap_or_else(|| json!({"sha256":null}));
            *text = format!(
                "factory-deleted:{}",
                metadata["sha256"].as_str().unwrap_or("unknown")
            );
            1
        }
        Value::Array(values) => values.iter_mut().map(redact_input_attachments).sum(),
        Value::Object(object) => {
            let mut count = 0;
            let mut removed = Vec::new();
            for key in ["files", "images"] {
                if let Some(Value::Array(files)) = object.get_mut(key) {
                    files.retain(|file| {
                        if let Some(metadata) = descriptor(file) {
                            removed.push(metadata);
                            count += 1;
                            false
                        } else {
                            true
                        }
                    });
                }
            }
            if !removed.is_empty() {
                let metadata = object
                    .entry(DELETED_INPUTS_KEY)
                    .or_insert_with(|| json!([]));
                if !metadata.is_array() {
                    *metadata = json!([]);
                }
                if let Some(metadata) = metadata.as_array_mut() {
                    metadata.extend(removed);
                }
            }
            if let Some(metadata) = descriptor_object(object) {
                if object.contains_key("data") {
                    object.insert("data".into(), Value::Null);
                }
                if object
                    .get("uri")
                    .and_then(Value::as_str)
                    .is_some_and(|uri| uri.starts_with("data:"))
                {
                    object.insert(
                        "uri".into(),
                        json!(format!(
                            "factory-deleted:{}",
                            metadata["sha256"].as_str().unwrap_or("unknown")
                        )),
                    );
                }
                object.insert("status".into(), json!("deleted"));
                object.insert("sha256".into(), metadata["sha256"].clone());
                count += 1;
            }
            count
                + object
                    .values_mut()
                    .map(redact_input_attachments)
                    .sum::<usize>()
        }
        _ => 0,
    }
}

#[cfg(test)]
#[path = "../tests/unit/input_purge/tests.rs"]
mod tests;
