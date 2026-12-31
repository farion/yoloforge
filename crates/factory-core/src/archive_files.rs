use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
pub const ARCHIVE_FILES_KEY: &str = "__yoloforge_files_v1";
pub const ARCHIVE_FILE_LIMIT: usize = 4 * 1024 * 1024;
pub const ARCHIVE_BLOB_LIMIT: u64 = 64 * 1024 * 1024;
pub const ARCHIVE_CHUNK_LIMIT: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveBlob {
    pub sha256: String,
    pub bytes: u64,
    pub uri: String,
    pub name: String,
    pub mime: String,
    pub message_id: String,
    pub source_revision: u64,
    pub captured_unix_ms: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveBlobChunk {
    pub file: ArchiveBlob,
    pub offset: u64,
    pub data: String,
}
impl ArchiveBlobChunk {
    pub fn new(file: ArchiveBlob, offset: u64, bytes: &[u8]) -> Self {
        Self {
            file,
            offset,
            data: STANDARD.encode(bytes),
        }
    }
    pub fn bytes(&self) -> Result<Vec<u8>, &'static str> {
        if self.data.len() > ARCHIVE_CHUNK_LIMIT.div_ceil(3) * 4 {
            return Err("Archive chunk too large");
        }
        let bytes = STANDARD
            .decode(&self.data)
            .map_err(|_| "Invalid archive chunk encoding")?;
        if bytes.is_empty() || bytes.len() > ARCHIVE_CHUNK_LIMIT {
            return Err("Invalid archive chunk size");
        }
        Ok(bytes)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArchiveBlobIndex {
    pub files: Vec<ArchiveBlob>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArchiveBlobProgress {
    pub next_offset: u64,
    pub complete: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveFile {
    pub uri: String,
    pub name: String,
    pub mime: String,
    pub status: String,
    pub sha256: Option<String>,
    pub data: Option<String>,
}
impl ArchiveFile {
    pub fn captured(
        uri: String,
        name: String,
        mime: String,
        bytes: &[u8],
    ) -> Result<Self, &'static str> {
        if bytes.len() > ARCHIVE_FILE_LIMIT {
            return Err("Archive file exceeds 4 MiB");
        }
        Ok(Self {
            uri,
            name,
            mime,
            status: "captured".into(),
            sha256: Some(format!("{:x}", Sha256::digest(bytes))),
            data: Some(STANDARD.encode(bytes)),
        })
    }
    pub fn bytes(&self) -> Result<Option<Vec<u8>>, &'static str> {
        if self.status != "captured" {
            return Ok(None);
        }
        let data = self.data.as_deref().ok_or("Archive file data missing")?;
        if data.len() > ARCHIVE_FILE_LIMIT.div_ceil(3) * 4 {
            return Err("Archive file exceeds size limit");
        }
        let bytes = STANDARD
            .decode(data)
            .map_err(|_| "Invalid archive file encoding")?;
        if bytes.len() > ARCHIVE_FILE_LIMIT
            || self.sha256.as_deref() != Some(format!("{:x}", Sha256::digest(&bytes)).as_str())
        {
            return Err("Archive file digest mismatch");
        }
        Ok(Some(bytes))
    }
}

const MAX_ATTACHMENTS: usize = 16;

/// Visit typed objects in document order. Stop as soon as the caller has enough results.
fn visit_attachments(
    value: &Value,
    depth: usize,
    visit: &mut impl FnMut(&Value, &str) -> bool,
) -> bool {
    if depth > 32 {
        return false;
    }
    match value {
        Value::Object(map) => {
            if let Some(mime) = value["mime"].as_str().filter(|mime| mime.len() <= 200) {
                if visit(value, mime) {
                    return true;
                }
            }
            map.iter().any(|(key, child)| {
                key != ARCHIVE_FILES_KEY && visit_attachments(child, depth + 1, visit)
            })
        }
        Value::Array(values) => values
            .iter()
            .any(|child| visit_attachments(child, depth + 1, visit)),
        _ => false,
    }
}

fn attachment_name(value: &Value) -> String {
    value["name"]
        .as_str()
        .unwrap_or("attachment.bin")
        .chars()
        .take(255)
        .collect()
}

/// Only typed URI attachments are considered, never URLs found in ordinary text/tool logs.
pub fn archive_file_references(value: &Value) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    visit_attachments(value, 0, &mut |item, mime| {
        if let Some(uri) = item["uri"].as_str() {
            if uri.len() <= 8192
                && !uri.starts_with("data:")
                && !out.iter().any(|(u, _, _)| u == uri)
            {
                out.push((uri.into(), attachment_name(item), mime.into()));
            }
        }
        out.len() == MAX_ATTACHMENTS
    });
    out
}

fn inline_attachment_data(value: &Value) -> Option<&str> {
    value["uri"]
        .as_str()
        .and_then(|uri| uri.strip_prefix("data:"))
        .and_then(|uri| uri.split_once(";base64,"))
        .map(|(_, data)| data)
        .or_else(|| value["data"].as_str())
}

/// Check attachment presence without decoding, hashing, or copying file payloads.
/// Invalid/oversized inline data is still an attachment and must remain visible.
pub fn has_archive_inline_files(value: &Value) -> bool {
    visit_attachments(value, 0, &mut |item, _| {
        inline_attachment_data(item).is_some()
    })
}

/// Prepare inline OpenCode attachments, including validation and digest creation.
/// This processes the entire payload; presentation code must cache the result
/// and use `has_archive_inline_files` for presence checks.
pub fn archive_inline_files(value: &Value) -> Vec<ArchiveFile> {
    let mut out = Vec::new();
    visit_attachments(value, 0, &mut |item, mime| {
        let Some(data) = inline_attachment_data(item) else {
            return false;
        };
        let name = attachment_name(item);
        let file = if data.len() <= ARCHIVE_FILE_LIMIT.div_ceil(3) * 4 {
            STANDARD.decode(data).ok().and_then(|bytes| {
                ArchiveFile::captured("inline".into(), name.clone(), mime.into(), &bytes).ok()
            })
        } else {
            None
        };
        out.push(file.unwrap_or_else(|| ArchiveFile {
            uri: "inline".into(),
            name,
            mime: mime.into(),
            status: "invalid_inline_data_or_over_limit".into(),
            sha256: None,
            data: None,
        }));
        out.len() == MAX_ATTACHMENTS
    });
    out
}
#[cfg(test)]
#[path = "../tests/unit/archive_files/tests.rs"]
mod tests;
