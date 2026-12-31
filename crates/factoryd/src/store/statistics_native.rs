use super::archive::valid_child_session_id;
use super::*;
use factory_core::statistics_measurements::*;
use factory_core::{statistics::*, statistics_native::*};
use factory_protocol::statistics::{IMPORT_BYTES, IMPORT_EVENTS};

fn fingerprint_valid(hash: &str) -> bool {
    matches!(hash.as_bytes().first(), Some(b'0' | b'1'))
        && hash.as_bytes().get(1) == Some(&b':')
        && hash.len() == 66
        && hash.as_bytes()[2..].iter().all(u8::is_ascii_hexdigit)
        && (!hash.starts_with("0:") || hash == format!("0:{:x}", Sha256::digest([])))
}
fn path_valid(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 4096
        && !path.contains('\0')
        && !path.starts_with('/')
        && !path.split(['/', '\\']).any(|s| s == ".." || s == ".git")
}
fn measurement_valid(file: &FileMeasurement) -> bool {
    path_valid(&file.path)
        && fingerprint_valid(&file.before_hash)
        && fingerprint_valid(&file.after_hash)
        && file.before_hash.starts_with("1:") == file.before_exists
        && file.after_hash.starts_with("1:") == file.after_exists
        && file.added <= i64::MAX as u64
        && file.removed <= i64::MAX as u64
        && (!(file.binary || !file.complete || file.before_hash == file.after_hash)
            || (file.added == 0 && file.removed == 0))
}

const SNAPSHOT_PATHS: &str = "SELECT DISTINCT f.path FROM statistics_files f
    JOIN statistics_sources s ON s.id=f.source_id
    LEFT JOIN statistics_native_events e ON e.id=f.native_event_id
    WHERE s.scope_kind='intent' AND s.scope_id=ANY($1::text[]) AND f.path>$2
      AND f.at_ms<=$3 AND COALESCE(e.kind,'')<>'intent.final' ORDER BY f.path LIMIT 64";

fn final_boundary(requested: Option<u64>, recorded: Option<u64>) -> u64 {
    requested
        .into_iter()
        .chain(recorded)
        .min()
        .unwrap_or(i64::MAX as u64)
        .min(i64::MAX as u64)
}

impl Store {
    pub fn report_native_statistics(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: factory_protocol::statistics::ReportNativeStatistics,
    ) -> Result<bool> {
        if !valid_child_session_id(&body.session_id)
            || body
                .parent_session_id
                .as_ref()
                .is_some_and(|s| !valid_child_session_id(s) || *s == body.session_id)
            || !page_within_limits(
                body.events.len(),
                body.events.iter().map(|event| event.files.len()).sum(),
                body.summaries.len(),
            )
            || serde_json::to_vec(&body)?.len() > IMPORT_BYTES
        {
            return Err(StoreError::Invalid("Invalid native statistics page"));
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction()?;
        // Historical measurements belong to the immutable execution owner, not
        // the stream's current scheduling owner. A handoff must not strand its
        // already recorded statistics, and grants still fence the original command.
        let command = super::command_storage::load(&tx, id)?;
        if command.runner_id != runner || command.ownership_epoch != body.ownership_epoch {
            return Err(StoreError::WorkOwnership(
                "Statistics command ownership changed; reconcile the original execution assignment",
            ));
        }
        if super::input_purges::requested(&tx, command.session_root())? {
            return Err(StoreError::SessionPurging);
        }
        if command.kind != CommandKind::RunAgent {
            return Err(StoreError::WorkConflict);
        }
        let root = command.session_id();
        if body.session_id == root {
            if body.parent_session_id.is_some() {
                return Err(StoreError::WorkConflict);
            }
        } else {
            let parent = body
                .parent_session_id
                .as_deref()
                .ok_or(StoreError::WorkConflict)?;
            if parent != root
                && !tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM statistics_native_sessions
                WHERE command_id=$1 AND session_id=$2 UNION ALL SELECT 1 FROM archive_subagents
                WHERE command_id=$1 AND session_id=$2)",
                    params![id.to_string(), parent],
                    |r| r.get::<_, bool>(0),
                )?
            {
                return Err(StoreError::WorkConflict);
            }
        }
        if body.observed_unix_ms > i64::MAX as u64 || body.active_unix_ms > body.observed_unix_ms {
            return Err(StoreError::Invalid("Invalid statistics observation clock"));
        }
        tx.execute("INSERT INTO statistics_native_sessions(command_id,session_id,parent_session_id) VALUES($1,$2,$3) ON CONFLICT DO NOTHING",
            params![id.to_string(),body.session_id,body.parent_session_id])?;
        let parent: Option<String> = tx.query_row(
            "SELECT parent_session_id FROM statistics_native_sessions
            WHERE command_id=$1 AND session_id=$2",
            params![id.to_string(), body.session_id],
            |r| r.get(0),
        )?;
        if parent != body.parent_session_id {
            return Err(StoreError::WorkConflict);
        }
        tx.execute("UPDATE statistics_native_sessions SET observed_ms=GREATEST(observed_ms,$2),active_ms=GREATEST(active_ms,$4)
            WHERE session_id=$1 AND command_id=$3 AND (observed_ms<$2 OR active_ms<$4)",
            params![body.session_id,body.observed_unix_ms,id.to_string(),body.active_unix_ms])?;
        let mut messages = std::collections::BTreeSet::new();
        for event in &body.events {
            if event.sequence == 0
                || event.sequence > i64::MAX as u64
                || event.at_ms > i64::MAX as u64
                || event.file_order > i64::MAX as u64
                || if event.kind == "intent.final" {
                    event.origin != id.to_string()
                        || body.session_id != root
                        || !factory_protocol::statistics::intent_snapshot_allowed(&command)
                } else {
                    !event.origin.is_empty()
                }
                || !matches!(
                    event.kind.as_str(),
                    "session.execution.started"
                        | "session.execution.succeeded"
                        | "session.execution.failed"
                        | "session.execution.interrupted"
                        | "session.tool.success"
                        | "session.tool.failed"
                        | "session.file.boundary"
                        | "session.revert.staged"
                        | "session.revert.cleared"
                        | "session.revert.failed"
                        | "session.wait.started"
                        | "session.wait.ended"
                        | "intent.final"
                )
                || event
                    .message_id
                    .as_ref()
                    .is_some_and(|id| id.len() > 1024 || id.contains('\0'))
                || event.part > 255
                || event.files.len() > 1
                || event.files.iter().any(|file| !measurement_valid(file))
            {
                return Err(StoreError::Invalid("Invalid native statistics fact"));
            }
            let fingerprint = format!("{:x}", Sha256::digest(serde_json::to_vec(event)?));
            let inserted=tx.execute("INSERT INTO statistics_native_events(session_id,sequence,at_ms,kind,missing_files,tool_id,origin,wait_id,file_order,fingerprint,message_id,command_id,part,metric_version)
                VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,1) ON CONFLICT(session_id,sequence,kind,origin,part) DO NOTHING",
                params![body.session_id,event.sequence,event.at_ms,event.kind,event.missing_files,event.tool_id,event.origin,event.wait_id,
                    event.file_order,fingerprint,event.message_id,id.to_string(),event.part])?;
            if inserted == 0 {
                let (previous, version): (String, u64) = tx.query_row(
                    "SELECT fingerprint,metric_version FROM statistics_native_events
                    WHERE session_id=$1 AND sequence=$2 AND kind=$3 AND origin=$4 AND part=$5",
                    params![
                        body.session_id,
                        event.sequence,
                        event.kind,
                        event.origin,
                        event.part
                    ],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                if version == 1 {
                    if previous != fingerprint {
                        return Err(StoreError::Invalid(
                            "Native statistics fact changed after publication",
                        ));
                    }
                    continue;
                }
                let old_key: u64 = tx.query_row(
                    "SELECT id FROM statistics_native_events
                    WHERE session_id=$1 AND sequence=$2 AND kind=$3 AND origin=$4 AND part=0",
                    params![body.session_id, event.sequence, event.kind, event.origin],
                    |r| r.get(0),
                )?;
                let same_header:bool=tx.query_row("SELECT at_ms=$2 AND missing_files=$3
                    AND tool_id IS NOT DISTINCT FROM $4 AND wait_id IS NOT DISTINCT FROM $5
                    AND file_order=$6 AND message_id IS NOT DISTINCT FROM $7 FROM statistics_native_events WHERE id=$1",
                    params![old_key,event.at_ms,event.missing_files,event.tool_id,event.wait_id,event.file_order,event.message_id],|r|r.get(0))?;
                let count: u64 = tx.query_row(
                    "SELECT COUNT(*) FROM statistics_native_files WHERE event_id=$1",
                    [old_key],
                    |r| r.get(0),
                )?;
                if !same_header || (count == 0) != event.files.is_empty() {
                    return Err(StoreError::Invalid(
                        "Legacy statistics identity changed during measurement migration",
                    ));
                }
                if let Some(incoming) = event.files.first() {
                    let old = file(&tx, old_key, 0)?;
                    let before = FileState::from_bytes(&old.before);
                    let after = FileState::from_bytes(&old.after);
                    let (added, removed) = if old.complete {
                        before.delta(&after)
                    } else {
                        (0, 0)
                    };
                    let expected = FileMeasurement {
                        path: old.path,
                        before_hash: before.identity(old.before_exists),
                        after_hash: after.identity(old.after_exists),
                        before_exists: old.before_exists,
                        after_exists: old.after_exists,
                        complete: old.complete,
                        binary: before.binary || after.binary,
                        added,
                        removed,
                    };
                    if incoming != &expected {
                        return Err(StoreError::Invalid(
                            "Legacy statistics measurement changed during migration",
                        ));
                    }
                }
                // Upgrade the old retained capture in place. The original source
                // is replayed locally, not uploaded again in a different encoding.
                tx.execute(
                    "UPDATE statistics_native_events SET fingerprint=$6,metric_version=1
                    WHERE session_id=$1 AND sequence=$2 AND kind=$3 AND origin=$4 AND part=$5",
                    params![
                        body.session_id,
                        event.sequence,
                        event.kind,
                        event.origin,
                        event.part,
                        fingerprint
                    ],
                )?;
            }
            let key:u64=tx.query_row("SELECT id FROM statistics_native_events WHERE session_id=$1 AND sequence=$2 AND kind=$3 AND origin=$4 AND part=$5",
                params![body.session_id,event.sequence,event.kind,event.origin,event.part],|r|r.get(0))?;
            if inserted == 0 {
                if !event.files.is_empty() {
                    tx.execute(
                        "INSERT INTO statistics_native_replay VALUES($1) ON CONFLICT DO NOTHING",
                        [key],
                    )?;
                }
            }
            for (position, file) in event.files.iter().enumerate() {
                tx.execute("INSERT INTO statistics_native_files(event_id,position,path,before_content,after_content,before_exists,after_exists,complete,
                    before_hash,after_hash,added,removed,\"binary\") VALUES($1,$2,$3,''::bytea,''::bytea,$4,$5,$6,$7,$8,$9,$10,$11)
                    ON CONFLICT(event_id,position) DO UPDATE SET before_content=excluded.before_content,after_content=excluded.after_content,
                        before_hash=excluded.before_hash,after_hash=excluded.after_hash,added=excluded.added,removed=excluded.removed,\"binary\"=excluded.\"binary\"",
                    params![key,position,file.path,file.before_exists,file.after_exists,file.complete,
                        file.before_hash,file.after_hash,file.added,file.removed,file.binary])?;
            }
            if event.tool_id.is_some() {
                if let Some(message) = &event.message_id {
                    messages.insert(message);
                }
            }
        }
        let mut summaries_changed = false;
        for summary in &body.summaries {
            if !path_valid(&summary.path)
                || !fingerprint_valid(&summary.before_hash)
                || !fingerprint_valid(&summary.after_hash)
                || summary.added > i64::MAX as u64
                || summary.removed > i64::MAX as u64
                || (summary.binary || summary.before_hash == summary.after_hash)
                    && (summary.added != 0 || summary.removed != 0)
            {
                return Err(StoreError::Invalid("Invalid local file summary"));
            }
            for scope in super::statistics::scopes(&tx, id)? {
                let saved:Option<FileSummary>=tx.query_row("SELECT revision::text,before_hash,after_hash,\"binary\",added,removed
                    FROM statistics_local_file_summaries WHERE scope_kind=$1 AND scope_id=$2 AND runner_id=$3 AND path=$4 FOR UPDATE",
                    params![scope.0,scope.1,runner.to_string(),summary.path],|row|Ok(FileSummary {
                        path:summary.path.clone(),revision:row.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                        before_hash:row.get(1)?,after_hash:row.get(2)?,binary:row.get(3)?,added:row.get(4)?,removed:row.get(5)?,
                    })).optional()?;
                if saved
                    .as_ref()
                    .is_some_and(|saved| saved.revision == summary.revision && saved != summary)
                {
                    return Err(StoreError::Invalid(
                        "Local file summary changed at the same revision",
                    ));
                }
                let updated=tx.execute("INSERT INTO statistics_local_file_summaries VALUES($1,$2,$3,$4,$5::numeric,$6,$7,$8,$9,$10)
                    ON CONFLICT(scope_kind,scope_id,runner_id,path) DO UPDATE SET revision=excluded.revision,
                    before_hash=excluded.before_hash,after_hash=excluded.after_hash,\"binary\"=excluded.\"binary\",
                    added=excluded.added,removed=excluded.removed WHERE statistics_local_file_summaries.revision<excluded.revision",
                    params![scope.0,scope.1,runner.to_string(),summary.path,summary.revision.to_string(),
                        summary.before_hash,summary.after_hash,summary.binary,summary.added,summary.removed])?;
                if updated > 0 {
                    summaries_changed = true;
                    tx.execute(
                        "INSERT INTO statistics_file_work VALUES($1,$2,$3) ON CONFLICT DO NOTHING",
                        params![scope.0, scope.1, summary.path],
                    )?;
                }
            }
        }
        if summaries_changed {
            // A summary-only report can retain its observation clock. Use the
            // existing command outbox event even when no native fact was added.
            tx.execute(
                "INSERT INTO statistics_work(kind,source) VALUES('command',$1)
                ON CONFLICT(kind,source) DO UPDATE SET revision=excluded.revision",
                [id.to_string()],
            )?;
        }
        for message in messages {
            // Only the latest archive owner of this exact native message can
            // currently contribute. Never enqueue a conversation's history.
            tx.execute("INSERT INTO statistics_work(kind,source)
                SELECT 'archive',source FROM (SELECT m.sequence::text AS source FROM archive_messages m
                    JOIN command_agents a ON a.command_id=m.command_id JOIN commands c ON c.id=m.command_id
                    WHERE COALESCE(a.continuation_root,a.command_id)=$1 AND m.child_session_id IS NOT DISTINCT FROM $2
                      AND m.message_id=$3 ORDER BY c.rowid DESC,m.sequence DESC LIMIT 1) owner
                ON CONFLICT(kind,source) DO UPDATE SET revision=excluded.revision",
                params![command.session_root().to_string(),body.parent_session_id.as_ref().map(|_|body.session_id.clone()),message])?;
        }
        tx.commit()?;
        Ok(true)
    }
    pub fn native_statistics_paths(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
        after: &str,
        through: Option<u64>,
    ) -> Result<factory_protocol::statistics::NativeStatisticsPaths> {
        use factory_protocol::statistics::NativeStatisticsPaths;
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let command = super::command_storage::list_for_ids(&db, &[id])?
            .pop()
            .ok_or(StoreError::WorkConflict)?;
        if command.runner_id != runner || command.ownership_epoch != epoch {
            return Err(StoreError::WorkConflict);
        }
        if !factory_protocol::statistics::intent_snapshot_allowed(&command) {
            return Err(StoreError::WorkConflict);
        }
        let native_through: u64 = db.query_row(
            "SELECT COALESCE(MAX(e.id),0) FROM statistics_native_events e
            JOIN statistics_native_sessions s ON s.session_id=e.session_id WHERE s.command_id=$1",
            [id.to_string()],
            |r| r.get(0),
        )?;
        let projected: u64 = db.query_row(
            "SELECT native_after FROM statistics_projection WHERE singleton",
            [],
            |r| r.get(0),
        )?;
        let replay: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM statistics_native_replay r
            JOIN statistics_native_events e ON e.id=r.event_id WHERE e.command_id=$1)",
            [id.to_string()],
            |r| r.get(0),
        )?;
        if !paths_ready(projected, native_through, replay) {
            return Ok(NativeStatisticsPaths {
                ready: false,
                paths: vec![],
            });
        }
        let intents = super::statistics::scopes(&db, id)?
            .into_iter()
            .filter(|(kind, _)| kind == "intent")
            .map(|(_, id)| id)
            .collect::<Vec<_>>();
        // A final event belongs to the immutable publication, not to all later
        // continuations of the same Intent. The retained legacy event supplies
        // this boundary even when an older Runner replays its measurement.
        let recorded: Option<u64> = db.query_row(
            "SELECT min(at_ms) FROM statistics_native_events
            WHERE command_id=$1 AND kind='intent.final'",
            [id.to_string()],
            |r| r.get(0),
        )?;
        let paths = db
            .prepare(SNAPSHOT_PATHS)?
            .query_map(
                params![intents, after, final_boundary(through, recorded)],
                |r| r.get::<_, String>(0),
            )?
            .collect::<pg::Result<Vec<_>>>()?;
        Ok(NativeStatisticsPaths { ready: true, paths })
    }
}

pub(super) fn file(tx: &Transaction<'_>, event: u64, position: usize) -> Result<FileObservation> {
    let (path,before,after,at,before_exists,after_exists,complete):(String,Vec<u8>,Vec<u8>,u64,bool,bool,bool)=tx.query_row(
        "SELECT f.path,f.before_content,f.after_content,CASE WHEN e.file_order>0 THEN e.file_order/1000 ELSE e.at_ms END,
            f.before_exists,f.after_exists,f.complete FROM statistics_native_files f
         JOIN statistics_native_events e ON e.id=f.event_id WHERE f.event_id=$1 AND f.position=$2",
        params![event,position],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?,r.get(6)?)))?;
    let measurement = tx.query_row(
        "SELECT before_hash,after_hash,added,removed,\"binary\" FROM statistics_native_files
        WHERE event_id=$1 AND position=$2",
        params![event, position],
        |r| {
            Ok(if let Some(before_hash) = r.get::<_, Option<String>>(0)? {
                Some(FileMeasurement {
                    path: path.clone(),
                    before_hash,
                    after_hash: r.get(1)?,
                    added: r.get(2)?,
                    removed: r.get(3)?,
                    binary: r.get(4)?,
                    before_exists,
                    after_exists,
                    complete,
                })
            } else {
                None
            })
        },
    )?;
    Ok(FileObservation {
        measurement,
        source_position: position,
        tool_id: format!("native/{event}"),
        path,
        before,
        after,
        at_ms: at,
        before_exists,
        after_exists,
        complete,
        reported_delta: None,
        reported_binary: false,
    })
}

pub(super) fn consume(
    tx: &Transaction<'_>,
    changed: &mut std::collections::BTreeSet<(String, String)>,
    dirty_commands: &[String],
) -> Result<()> {
    let mut changed_sessions = std::collections::BTreeSet::new();
    let after: u64 = tx.query_row(
        "SELECT native_after FROM statistics_projection WHERE singleton",
        [],
        |r| r.get(0),
    )?;
    let events=tx.prepare("SELECT id,session_id,sequence,at_ms,kind,missing_files,tool_id,origin,wait_id,file_order,message_id,command_id,part FROM statistics_native_events
        WHERE id>$1 OR id IN (SELECT event_id FROM statistics_native_replay) ORDER BY id LIMIT 64")?
        .query_map([after],|r|Ok((r.get::<_,u64>(0)?,r.get::<_,String>(1)?,NativeStatisticEvent {
            sequence:r.get(2)?,at_ms:r.get(3)?,kind:r.get(4)?,missing_files:r.get(5)?,tool_id:r.get(6)?,origin:r.get(7)?,wait_id:r.get(8)?,
            file_order:r.get(9)?,message_id:r.get(10)?,files:vec![],
        },r.get::<_,String>(11)?,r.get::<_,u64>(12)?)))?.collect::<pg::Result<Vec<_>>>()?;
    for (id, session, event, owner, part) in events {
        changed_sessions.insert(session.clone());
        let commands = tx
            .prepare(
                "SELECT command_id,parent_session_id FROM statistics_native_sessions
            WHERE session_id=$1 AND command_id=$2",
            )?
            .query_map(params![session, owner], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
            })?
            .collect::<pg::Result<Vec<_>>>()?;
        let mut state=tx.query_row("SELECT sequence,kind,since_ms,executing,observed_through FROM statistics_native_activity WHERE session_id=$1",
            [&session],|r|Ok(NativeActivity {cursor:ActivityCursor {sequence:r.get(0)?,kind:r.get(1)?,since:r.get(2)?},
                executing:r.get(3)?,waits:Default::default(),observed_through:r.get(4)?}))
            .optional()?.unwrap_or_default();
        state.waits = tx
            .prepare("SELECT wait_id FROM statistics_native_waits WHERE session_id=$1")?
            .query_map([&session], |r| r.get::<_, String>(0))?
            .collect::<pg::Result<_>>()?;
        let mut observation = if commands.iter().any(|(_, parent)| parent.is_some()) {
            event.observe(&mut state)
        } else {
            Observation::default()
        };
        if event.missing_files
            && event.kind != "intent.final"
            && commands.iter().all(|(_, parent)| parent.is_none())
        {
            observation.count("coverage", "tools_without_file_measurements", "", 1);
        }
        let positions=tx.prepare("SELECT f.position FROM statistics_native_files f JOIN statistics_native_events e ON e.id=f.event_id
            WHERE f.event_id=$1 AND (e.metric_version=0 OR f.position=0) ORDER BY f.position")?
            .query_map([id],|r|r.get::<_,u64>(0))?.collect::<pg::Result<Vec<_>>>()?;
        let files = positions
            .into_iter()
            .map(|position| file(tx, id, position as usize))
            .collect::<Result<Vec<_>>>()?;
        if matches!(
            event.kind.as_str(),
            "session.file.boundary"
                | "session.tool.success"
                | "session.tool.failed"
                | "session.revert.staged"
                | "session.revert.cleared"
                | "session.revert.failed"
        ) && !event.missing_files
        {
            for metric in ["volume_added", "volume_removed", "volume_files"] {
                observation.count("files", metric, "", 0);
            }
            if files.is_empty() {
                for metric in ["net_files", "net_added", "net_removed"] {
                    observation.count("files", metric, "", 0);
                }
            }
        }
        for file in files
            .iter()
            .filter(|file| event.kind != "intent.final" && file.complete)
        {
            let (added, removed) = file.delta();
            let ty = file_type(&file.path, file.binary());
            for dimension in ["", ty.as_str()] {
                observation.count("files", "volume_added", dimension, added);
                observation.count("files", "volume_removed", dimension, removed);
            }
        }
        let mut scopes = std::collections::BTreeSet::new();
        for (command, _) in &commands {
            scopes.extend(super::statistics::scopes(
                tx,
                command.parse().map_err(|_| StoreError::Internal)?,
            )?);
        }
        for scope in scopes {
            let mut source = format!(
                "native/{session}/{}/{}/{}",
                event.kind, event.sequence, event.origin
            );
            if part > 0 {
                source.push_str(&format!("/part/{part}"));
            }
            let mut observation = observation.clone();
            if id <= after && part == 0 {
                observation.intervals=tx.prepare("SELECT i.kind,i.start_ms,i.end_ms FROM statistics_intervals i
                    JOIN statistics_sources s ON s.id=i.source_id WHERE s.scope_kind=$1 AND s.scope_id=$2 AND s.source=$3 ORDER BY i.position")?
                    .query_map(params![scope.0,scope.1,source],|r|Ok(Interval {kind:r.get(0)?,start:r.get(1)?,end:r.get(2)?}))?
                    .collect::<pg::Result<Vec<_>>>()?;
            }
            if super::statistics::replace(
                tx,
                &scope,
                &source,
                event.file_order.max(id),
                0,
                &observation,
            )? {
                super::statistics::replace_files(tx, &scope, &source, None, Some(id), &files)?;
                changed.insert(scope);
            }
        }
        // Old multi-file captures remain readable until their projection links
        // have been replaced in this same transaction. Never leave a window
        // where a queued net calculation references already deleted content.
        tx.execute("DELETE FROM statistics_native_files f WHERE f.event_id=$1 AND f.position>0
            AND EXISTS(SELECT 1 FROM statistics_native_events e WHERE e.id=f.event_id AND e.metric_version=1)
            AND NOT EXISTS(SELECT 1 FROM statistics_files p WHERE p.native_event_id=f.event_id AND p.position=f.position)",[id])?;
        tx.execute("INSERT INTO statistics_native_activity(session_id,sequence,kind,since_ms,executing,command_id,observed_through)
            VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(session_id)
            DO UPDATE SET sequence=excluded.sequence,kind=excluded.kind,since_ms=excluded.since_ms,
                executing=excluded.executing,command_id=excluded.command_id,observed_through=excluded.observed_through",
            params![session,state.cursor.sequence,state.cursor.kind,state.cursor.since,state.executing,owner,state.observed_through])?;
        tx.execute(
            "DELETE FROM statistics_native_waits WHERE session_id=$1",
            [&session],
        )?;
        for wait in state.waits {
            tx.execute(
                "INSERT INTO statistics_native_waits VALUES($1,$2)",
                params![session, wait],
            )?;
        }
        tx.execute("UPDATE statistics_projection SET native_after=GREATEST(native_after,$1) WHERE singleton",[id])?;
        tx.execute(
            "DELETE FROM statistics_native_replay WHERE event_id=$1",
            [id],
        )?;
    }
    let active=tx.prepare("SELECT a.session_id,a.kind,a.since_ms,a.command_id,a.observed_through FROM statistics_native_activity a
        WHERE (a.session_id=ANY($1::text[]) OR a.command_id=ANY($2::text[]))
          AND (a.kind IS NOT NULL OR EXISTS(SELECT 1 FROM statistics_sources s WHERE s.source='native/open/'||a.session_id))
          AND NOT EXISTS(SELECT 1 FROM statistics_native_events e WHERE e.session_id=a.session_id
              AND e.sequence>a.sequence)
         ORDER BY a.sampled_ms,a.session_id")?
        .query_map(params![changed_sessions.into_iter().collect::<Vec<_>>(),dirty_commands.to_vec()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,Option<String>>(1)?,r.get::<_,u64>(2)?,
            r.get::<_,String>(3)?,r.get::<_,u64>(4)?)))?
        .collect::<pg::Result<Vec<_>>>()?;
    let now = super::super::unix_ms();
    for (session, kind, since, owner, known) in active {
        let (observed, running): (u64, u64) = tx.query_row(
            "SELECT COALESCE(MAX(observed_ms),0),COALESCE(MAX(active_ms),0)
            FROM statistics_native_sessions WHERE session_id=$1",
            [&session],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let mut observation = Observation::default();
        let interval = observed_open_interval(kind.as_deref(), since, known, observed, running);
        let through = interval.as_ref().map_or(known, |interval| interval.end);
        if let Some(interval) = interval {
            observation.intervals.push(interval);
        }
        let scopes =
            super::statistics::scopes(tx, owner.parse().map_err(|_| StoreError::Internal)?)?;
        for scope in scopes {
            if super::statistics::replace(
                tx,
                &scope,
                &format!("native/open/{session}"),
                0,
                0,
                &observation,
            )? {
                changed.insert(scope);
            }
        }
        tx.execute("UPDATE statistics_native_activity SET sampled_ms=$2,observed_through=GREATEST(observed_through,$3)
            WHERE session_id=$1 AND observed_through<$3",params![session,now,through])?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/store/statistics_native/tests.rs"]
mod tests;

fn page_within_limits(events: usize, files: usize, summaries: usize) -> bool {
    events <= IMPORT_EVENTS && files <= 256 && summaries <= 64
}

fn paths_ready(projected: u64, through: u64, replay: bool) -> bool {
    projected >= through && !replay
}
