//! Native conversation keys are independent of archive/revision cursors.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Private archive envelope, removed before hashing/storing native content.
pub const ENVELOPE: &str = "__yoloforge_native_order_v1";
pub const SESSION_STRIDE: u64 = 1 << 32;

/// Keep the entire original metadata (including absence/null) in the private
/// transport wrapper. The existing lossless metadata adapter persists this in
/// the runner outbox without expanding the native message schema.
pub fn wrap(message:&mut serde_json::Value, position:u64) {
    let Some(object)=message.as_object_mut() else { return; };
    let original=object.remove("metadata");
    let mut envelope=serde_json::json!({"position":position});
    if let Some(original)=original {envelope["original"]=original;}
    object.insert("metadata".into(),serde_json::json!({ENVELOPE:envelope}));
}

pub fn unwrap(message:&mut serde_json::Value)->Result<Option<u64>, &'static str> {
    let Some(envelope)=message.get("metadata").and_then(|m|m.get(ENVELOPE)).cloned() else {return Ok(None);};
    let position=envelope["position"].as_u64().ok_or("Invalid native conversation position")?;
    let object=message.as_object_mut().ok_or("Invalid native message")?;
    object.remove("metadata");
    if let Some(original)=envelope.get("original") {object.insert("metadata".into(),original.clone());}
    Ok(Some(position))
}

/// Root creation order groups unrelated sessions; native sequence orders their
/// messages. Odd slots are reserved for facts attached after a native message.
pub fn position(root: u64, native: u64, after: bool) -> Option<u64> {
    if root >= 1 << 31 || native >= (1 << 31) - 1 { return None; }
    Some(root * SESSION_STRIDE + (native + 1) * 2 + u64::from(after))
}
/// Steered user prompts can share a native turn. Only its idle boundary, not
/// the next prompt or a wall clock, closes that turn.
pub fn publication_boundary(start:u64,idle_boundaries:impl IntoIterator<Item=u64>)->Option<u64> {
    idle_boundaries.into_iter().filter(|position|*position>start).min()
}

#[derive(Clone, Debug)]
pub struct PageRow {
    pub sequence:u64,
    pub revision:u64,
    pub captured:u64,
    pub bytes:usize,
    pub position:u64,
    /// History: message identity. Catch-up: update-event sequence.
    pub cursor:u64,
}

pub struct PagePlan {
    pub rows:Vec<PageRow>,
    pub next_after:u64,
    pub next_before:Option<u64>,
    pub more:bool,
}

/// Bound native header pages before reconstructing bodies. A metadata update
/// may reference an old content sequence; the update cursor must still advance.
pub fn plan_page(rows:impl IntoIterator<Item=PageRow>,after:Option<u64>,latest:u64)->PagePlan {
    let mut plan=PagePlan {rows:vec![],next_after:after.unwrap_or(latest),next_before:None,more:false};
    let mut bytes=0;
    let mut oldest=None;
    for (index,row) in rows.into_iter().enumerate() {
        if index>=32 || !plan.rows.is_empty() && bytes+row.bytes>8*1024*1024 {
            plan.more=true;
            break;
        }
        if after.is_some() {plan.next_after=row.cursor;}
        oldest=Some(row.cursor);
        if !plan.rows.iter().any(|old|old.sequence==row.sequence) {
            bytes+=row.bytes;
            plan.rows.push(row);
        }
    }
    if after.is_none() && plan.more {plan.next_before=oldest;}
    plan
}

/// Retired wire contract, retained only for old runner compatibility.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArchiveOrderRepair {
    pub command_id: crate::CommandId,
    pub session_id: String,
    pub message_ids: Vec<String>,
}

/// In-flight old-runner reports are consumed without changing archive order.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArchiveOrderReport {
    pub session_id: String,
    #[serde(default)]
    pub positions: BTreeMap<String, u64>,
    #[serde(default)]
    pub captured_order: bool,
    #[serde(default)]
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conversation_order_survives_live_first_revisions_late_history_and_bad_clocks() {
        let native = [("old",0),("answer",8),("tool",17),("new",47),("reply",49)];
        for arrivals in [[3,4,0,2,1], [4,2,1,0,3], [0,1,2,3,4]] {
            let mut messages=BTreeMap::new();
            for index in arrivals.into_iter().chain([4,1,4]) {
                let (id,seq)=native[index];
                messages.insert(id,position(7,seq,false).unwrap());
            }
            let mut rows=messages.into_iter().collect::<Vec<_>>();
            rows.sort_by_key(|(_,position)|*position);
            assert_eq!(rows.iter().map(|(id,_)|*id).collect::<Vec<_>>(),["old","answer","tool","new","reply"]);
        }
        assert!(position(7,49,true)<position(7,50,false));
        assert!(position(7,100,false)<position(8,0,false));
        assert!(position(1<<31,0,false).is_none());
    }
    #[test]
    fn transport_wrapper_preserves_every_original_metadata_shape_and_native_content() {
        for original in [
            serde_json::json!({"id":"msg_a","type":"user"}),
            serde_json::json!({"id":"msg_a","metadata":null}),
            serde_json::json!({"id":"msg_a","metadata":{"custom":"a\u{0000}b",ENVELOPE:{"user":"original"}}}),
        ] {
            let mut message=original.clone();
            wrap(&mut message,47);
            let native=crate::native_archive::NativeArchiveMessage::from_wire(&message).unwrap();
            let stored=native.to_storage();
            message=crate::native_archive::NativeArchiveMessage::from_storage(&stored).unwrap().into_wire();
            assert_eq!(unwrap(&mut message),Ok(Some(47)));
            assert_eq!(message,original);
            assert_eq!(unwrap(&mut serde_json::json!({"id":"unknown"})),Ok(None));
        }
    }
    #[test]
    fn pagination_keeps_native_positions_content_revisions_and_update_cursors_independent() {
        let row=|sequence,position,cursor|PageRow {sequence,revision:1,captured:0,bytes:1,position,cursor};
        let updated=plan_page([row(8,47,400),row(8,47,401)],Some(300),401);
        assert_eq!(updated.rows.len(),1,"a position update need not copy content");
        assert_eq!(updated.rows[0].sequence,8);
        assert_eq!(updated.rows[0].position,47);
        assert_eq!(updated.next_after,401);
        let history=plan_page((0..33).map(|i|row(200+i,32-i,200+i)),None,500);
        assert_eq!(history.rows.len(),32);
        assert_eq!(history.next_after,500);
        assert_eq!(history.next_before,Some(231),"identity anchor is neither native position nor update cursor");
        assert!(history.more);
        let next=plan_page([row(232,0,232)],None,600);
        assert_eq!(next.rows[0].position,0);
        assert!(next.next_before.is_none());
    }
    #[test]
    fn publication_stays_after_its_turn_including_steered_prompts_tools_and_answer() {
        let boundary=publication_boundary(11,[10,30,50]).unwrap();
        let mut rows=vec![
            ("prompt",position(1,11,false).unwrap()),
            ("steered",position(1,20,false).unwrap()),
            ("tool",position(1,21,false).unwrap()),
            ("answer",position(1,25,false).unwrap()),
            ("idle",position(1,30,false).unwrap()),
            ("handoff-a",position(1,boundary,true).unwrap()),
            ("handoff-b",position(1,boundary,true).unwrap()),
            ("next",position(1,40,false).unwrap()),
        ];
        rows.sort_by_key(|(id,position)|(*position,*id));
        assert_eq!(rows.iter().map(|(id,_)|*id).collect::<Vec<_>>(),
            ["prompt","steered","tool","answer","idle","handoff-a","handoff-b","next"]);
    }
}
