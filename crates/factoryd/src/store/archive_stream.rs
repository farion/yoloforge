//! The existing SSE feed delivers archive changes, not archive invalidations.
//! Events store only a revision reference; native bodies remain in their one
//! relational archive. Reconnection replays the same message identities.
use super::*;
use std::collections::BTreeMap;

type StreamRow=(u64,u64,u64,u64,Option<u64>,Option<bool>,u64,Option<u64>);

fn stream_window(revision:u64,rows:Vec<StreamRow>,mut bodies:BTreeMap<u64,serde_json::Value>,
    status:Option<ArchiveStatus>)->Result<ArchiveWindow> {
    let mut positions=BTreeMap::new();
    let mut latest=0;
    let mut entries=Vec::new();
    for (sequence,sample_revision,captured_unix_ms,identity,native,after,ordinal,changed) in rows {
        let position=native.and_then(|native|factory_core::conversation_order::position(ordinal,native,after.unwrap_or(false)))
            .unwrap_or(identity);
        positions.insert(sequence,position);
        latest=latest.max(sequence).max(changed.unwrap_or(0));
        entries.push(ArchivedMessage {sequence,sample_revision,captured_unix_ms,
            message:bodies.remove(&sequence).ok_or(StoreError::Internal)?});
    }
    // A later status must not mark an earlier replay frame complete.
    Ok(ArchiveWindow {
        status:status.filter(|s|s.revision==revision),entries,positions,
        next_after:latest,next_before:None,latest_sequence:latest,more_newer:false,
    })
}

impl Store {
    pub fn desktop_stream_events(&self, after:u64, limit:u32)->Result<EventPage> {
        // Header pages used to contain no native bodies. Bound the number of
        // full (up to 8 MiB) frames held by one connection during replay.
        if !(1..=500).contains(&limit) {return Err(StoreError::Invalid("Invalid event limit"));}
        let mut page=self.event_headers(after,limit.min(4))?;
        let sequences=page.events.iter().filter(|e|matches!(e.kind.as_str(),
            "archive.updated"|"release.started"|"release.finished"))
            .map(|e|e.sequence).collect::<Vec<_>>();
        if sequences.is_empty() {return Ok(page);}
        let mut db=self.0.read().map_err(|_|StoreError::Internal)?;
        let tx=db.read_transaction()?;
        let mapping=tx.prepare("SELECT sequence,history_id FROM factory_event_feed WHERE sequence=ANY($1::bigint[])")?
            .query_map([sequences.iter().map(ToString::to_string).collect::<Vec<_>>()],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,u64>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        let mut payloads=super::structured_storage::event_payloads_by_sequences(&tx,
            &mapping.iter().map(|(_,id)|*id).collect::<Vec<_>>())?;
        let revisions=mapping.into_iter().filter_map(|(cursor,id)|payloads.remove(&id).map(|p|(cursor,p)))
            .collect::<BTreeMap<_,_>>();
        for event in page.events.iter_mut().filter(|e|e.kind.starts_with("release.")) {
            attach_release(event, revisions.get(&event.sequence).ok_or(StoreError::Internal)?)?;
        }
        for event in page.events.iter_mut().filter(|e|e.kind=="archive.updated") {
            let id:CommandId=event.aggregate_id.parse().map_err(|_|StoreError::Internal)?;
            let revision=revisions.get(&event.sequence).and_then(serde_json::Value::as_u64)
                .ok_or(StoreError::Internal)?;
            // New content and position-only corrections have different indexes.
            // Select them independently instead of joining the entire history
            // against its ordering rows for each subscriber and revision.
            let rows=tx.prepare("WITH owner AS MATERIALIZED (
                SELECT root.id,root.rowid FROM command_agents a
                JOIN commands root ON root.id=COALESCE(a.continuation_root,a.command_id)
                WHERE a.command_id=$1
            ), fresh AS MATERIALIZED (
                SELECT sequence,message_id,sample_revision,captured_unix_ms,fingerprint FROM archive_messages
                WHERE command_id=$1 AND child_session_id IS NULL AND sample_revision=$2
            )
            SELECT m.sequence,m.sample_revision,m.captured_unix_ms,
                h.identity_sequence,o.native_position,o.after_native,root.rowid,o.changed_sequence,m.fingerprint
                FROM fresh m CROSS JOIN owner root
                JOIN archive_conversation_messages h ON h.command_id=$1 AND h.child_id='' AND h.message_id=m.message_id
                LEFT JOIN archive_conversation_order o ON o.root_id=root.id AND o.child_id='' AND o.message_id=m.message_id
            UNION ALL
            SELECT m.sequence,m.sample_revision,m.captured_unix_ms,
                h.identity_sequence,o.native_position,o.after_native,root.rowid,o.changed_sequence,m.fingerprint
                FROM owner root JOIN archive_conversation_order o ON o.root_id=root.id AND o.child_id=''
                JOIN archive_conversation_messages h ON h.command_id=$1 AND h.child_id='' AND h.message_id=o.message_id
                JOIN archive_messages m ON m.sequence=h.content_sequence AND m.command_id=$1 AND m.message_id=h.message_id
                WHERE m.child_session_id IS NULL AND m.sample_revision<$2
                    AND o.changed_sequence>COALESCE((SELECT previous.sequence FROM archive_messages previous
                        WHERE previous.command_id=$1 AND previous.child_session_id IS NULL
                            AND previous.sample_revision<$2 ORDER BY previous.sequence DESC LIMIT 1),0)
            ORDER BY 1")?.query_map(params![id.to_string(),revision],|r| {
                    Ok(((r.get::<_,u64>(0)?,r.get::<_,u64>(1)?,r.get::<_,u64>(2)?,
                        r.get::<_,u64>(3)?,r.get::<_,Option<u64>>(4)?,r.get::<_,Option<bool>>(5)?,
                        r.get::<_,u64>(6)?,r.get::<_,Option<u64>>(7)?),r.get::<_,String>(8)?))
                })?.collect::<pg::Result<Vec<_>>>()?;
            let cache=self.4.lock().map_err(|_|StoreError::Internal)?.archive_bodies.clone();
            let (rows,keys):(Vec<_>,Vec<_>)=rows.into_iter().map(|(row,hash)|(row,(row.0,hash))).unzip();
            let bodies=cache.load(&tx,keys)?;
            let status=super::archive_state_storage::status(&tx,id)?;
            event.payload["archive"]=serde_json::to_value(stream_window(revision,rows,bodies,status)?)?;
        }
        Ok(page)
    }
}

fn attach_release(event: &mut FactoryEvent, payload: &serde_json::Value) -> Result<()> {
    let release: factory_protocol::releases::Release = serde_json::from_value(payload.clone())?;
    event.payload["project_id"] = serde_json::to_value(release.project)?;
    event.payload["release"] = serde_json::to_value(release)?;
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/store/archive_stream_tests.rs"]
mod tests;
