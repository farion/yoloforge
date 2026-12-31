//! Native conversation keys are independent of archive/revision cursors.

/// Private archive envelope, removed before hashing/storing native content.
pub const ENVELOPE: &str = "__yoloforge_native_order_v1";
pub const BODY_REFERENCE: &str = "yoloforge-archive-reference-v1";
pub const BODY_HEADER: &str = "x-factory-archive-bodies";
pub type BodyInventory = std::collections::BTreeMap<String, (u64, String)>;

/// Keep the native position in the ordinary transport envelope. Hash exactly
/// the same unwrapped bytes as the Factory, including original metadata.
pub fn reference(message: &serde_json::Value, known: &BodyInventory) -> Option<serde_json::Value> {
    use sha2::{Digest, Sha256};
    let mid = message["id"].as_str()?;
    let (sequence, hash) = known.get(mid)?;
    let mut body = message.clone();
    let position = unwrap(&mut body).ok()??;
    let mut digest = Sha256::new();
    serde_json::to_writer(&mut digest, &body).ok()?;
    if format!("{:x}", digest.finalize()) != *hash {
        return None;
    }
    let mut link = serde_json::json!({"id":mid,"type":BODY_REFERENCE,
        "metadata":{"sequence":sequence,"fingerprint":hash}});
    wrap(&mut link, position);
    Some(link)
}
pub const SESSION_STRIDE: u64 = 1 << 32;

/// Keep the entire original metadata (including absence/null) in the private
/// transport wrapper. The existing lossless metadata adapter persists this in
/// the runner outbox without expanding the native message schema.
pub fn wrap(message: &mut serde_json::Value, position: u64) {
    let Some(object) = message.as_object_mut() else {
        return;
    };
    let original = object.remove("metadata");
    let mut envelope = serde_json::json!({"position":position});
    if let Some(original) = original {
        envelope["original"] = original;
    }
    object.insert("metadata".into(), serde_json::json!({ENVELOPE:envelope}));
}

pub fn unwrap(message: &mut serde_json::Value) -> Result<Option<u64>, &'static str> {
    let Some(envelope) = message
        .get("metadata")
        .and_then(|m| m.get(ENVELOPE))
        .cloned()
    else {
        return Ok(None);
    };
    let position = envelope["position"]
        .as_u64()
        .ok_or("Invalid native conversation position")?;
    let object = message.as_object_mut().ok_or("Invalid native message")?;
    object.remove("metadata");
    if let Some(original) = envelope.get("original") {
        object.insert("metadata".into(), original.clone());
    }
    Ok(Some(position))
}

/// Root creation order groups unrelated sessions; native sequence orders their
/// messages. Odd slots are reserved for facts attached after a native message.
pub fn position(root: u64, native: u64, after: bool) -> Option<u64> {
    if root >= 1 << 31 || native >= (1 << 31) - 1 {
        return None;
    }
    Some(root * SESSION_STRIDE + (native + 1) * 2 + u64::from(after))
}
/// Steered user prompts can share a native turn. Only its idle boundary, not
/// the next prompt or a wall clock, closes that turn.
pub fn publication_boundary(
    start: u64,
    idle_boundaries: impl IntoIterator<Item = u64>,
) -> Option<u64> {
    idle_boundaries
        .into_iter()
        .filter(|position| *position > start)
        .min()
}

#[derive(Clone, Debug)]
pub struct PageRow {
    pub sequence: u64,
    pub revision: u64,
    pub captured: u64,
    pub bytes: usize,
    pub position: u64,
    /// History: message identity. Catch-up: update-event sequence.
    pub cursor: u64,
}

pub struct PagePlan {
    pub rows: Vec<PageRow>,
    pub next_after: u64,
    pub next_before: Option<u64>,
    pub more: bool,
}

/// Bound native header pages before reconstructing bodies. A metadata update
/// may reference an old content sequence; the update cursor must still advance.
pub fn plan_page(
    rows: impl IntoIterator<Item = PageRow>,
    after: Option<u64>,
    latest: u64,
) -> PagePlan {
    plan_read(rows, after, latest, false)
}

/// Complete selected documents use the same order/deduplication without page cutoffs.
pub fn plan_read(
    rows: impl IntoIterator<Item = PageRow>,
    after: Option<u64>,
    latest: u64,
    complete: bool,
) -> PagePlan {
    let mut plan = PagePlan {
        rows: vec![],
        next_after: after.unwrap_or(latest),
        next_before: None,
        more: false,
    };
    let mut bytes = 0;
    let mut oldest = None;
    let mut emitted = std::collections::HashSet::new();
    for (index, row) in rows.into_iter().enumerate() {
        let fresh = emitted.insert(row.sequence);
        if !complete
            && (index >= 32
                || fresh && !plan.rows.is_empty() && bytes + row.bytes > 8 * 1024 * 1024)
        {
            plan.more = true;
            break;
        }
        if after.is_some() {
            plan.next_after = row.cursor;
        }
        oldest = Some(row.cursor);
        if fresh {
            bytes += row.bytes;
            plan.rows.push(row);
        }
    }
    if after.is_none() && plan.more {
        plan.next_before = oldest;
    }
    plan
}

#[cfg(test)]
#[path = "../tests/unit/conversation_order/tests.rs"]
mod tests;
