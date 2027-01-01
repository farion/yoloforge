use super::*;
#[path = "archive_references.rs"]
mod references;

fn archive_prefix(sizes: impl Iterator<Item = u64>) -> usize {
    let mut total = 0u64;
    let mut count = 0;
    for size in sizes.take(128) {
        total = total.saturating_add(size);
        // The first message must always advance the cursor, even for large media.
        if count > 0 && total > 1024 * 1024 {
            break;
        }
        count += 1;
    }
    count
}

fn archive_notification(status: &ArchiveStatus, content_changed: bool) -> Option<Revision> {
    (content_changed || status.final_scan_complete).then_some(Revision(status.revision))
}

fn archive_revision_allowed(
    previous: Option<&ArchiveStatus>,
    revision: u64,
    retained_revision: Option<u64>,
) -> bool {
    match previous {
        Some(previous) => {
            !previous.final_scan_complete && previous.revision.checked_add(1) == Some(revision)
        }
        // A missing receipt is not an empty archive. Keep the Runner's durable
        // outbox and revision, and re-establish its receipt above retained content.
        // Never renumber existing messages or manufacture a final-scan receipt.
        None => retained_revision.map_or(revision == 1, |retained| revision > retained),
    }
}

fn visible_subagent_change(was_complete: bool, complete: bool, messages_changed: bool) -> bool {
    (!was_complete && complete) || messages_changed
}

#[cfg(test)]
#[path = "../../tests/unit/store/archive_events.rs"]
mod event_tests;

impl Store {
    pub fn report_subagent(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: factory_protocol::subagents::ReportSubagent,
    ) -> Result<bool> {
        let child = body.child;
        if !valid_child_session_id(&child.session_id)
            || !valid_child_session_id(&child.parent_session_id)
            || child.session_id == child.parent_session_id
            || child.title.len() > 2048
            || body.messages.len() > 16
            || serde_json::to_vec(&body.messages)?.len() > 8 * 1024 * 1024
        {
            return Err(StoreError::Invalid("Invalid subagent archive page"));
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let command = super::work::command_access(&tx, id, runner, body.ownership_epoch, true)?;
        let root = command.session_id();
        let key = id.to_string();
        if command.kind != CommandKind::RunAgent
            || command.state == CommandState::Pending
            || child.session_id == root
            || super::project_agents::deleting(&tx, command.session_root())?
            || super::termination::load(&tx, id)?
                .is_some_and(|t| t.state == TerminationState::Stopped)
        {
            return Err(StoreError::WorkConflict);
        }
        if child.parent_session_id != root && !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM archive_subagents WHERE command_id=$1 AND session_id=$2)",
            params![key,child.parent_session_id], |r|r.get::<_,bool>(0))? {
            return Err(StoreError::WorkConflict);
        }
        tx.execute("INSERT INTO archive_subagents(command_id,session_id,parent_session_id,title) VALUES($1,$2,$3,$4)
            ON CONFLICT(command_id,session_id) DO NOTHING", params![key,child.session_id,child.parent_session_id,child.title])?;
        let (parent, complete): (String, bool) = tx.query_row(
            "SELECT parent_session_id,complete FROM archive_subagents
            WHERE command_id=$1 AND session_id=$2",
            params![key, child.session_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        if parent != child.parent_session_id {
            return Err(StoreError::WorkConflict);
        }
        let mut changed = false;
        let mut seen = std::collections::HashSet::new();
        for mut message in body.messages.clone() {
            super::conversation_order::capture(&tx, id, &child.session_id, &mut message)?;
            let message = &message;
            let mid = message["id"]
                .as_str()
                .ok_or(StoreError::Invalid("Missing subagent message ID"))?;
            line(mid, 200)?;
            if !seen.insert(mid.to_owned())
                || message
                    .get("sessionID")
                    .is_some_and(|v| v != &child.session_id)
                || message["type"] == PUBLICATION_ARCHIVE_TYPE
                || message["type"] == factory_core::conversation_order::BODY_REFERENCE
            {
                return Err(StoreError::Invalid("Foreign subagent message"));
            }
            let data = serde_json::to_vec(message)?;
            let hash = format!("{:x}", Sha256::digest(&data));
            let previous: Option<(u64,String)> = tx.query_row("SELECT sequence,fingerprint FROM archive_messages WHERE command_id=$1 AND child_session_id=$2
                AND message_id=$3",params![key,child.session_id,mid],|r|Ok((r.get(0)?,r.get(1)?))).optional()?;
            if let Some((seq, previous)) = previous {
                if previous != hash {
                    super::structured_storage::update_archive_message(
                        &tx,
                        seq,
                        &hash,
                        message,
                        data.len(),
                    )?;
                    changed = true;
                }
                debug_assert!(seq > 0);
                continue;
            }
            let seq = super::structured_storage::insert_archive_message(
                &tx,
                id,
                mid,
                &hash,
                1,
                super::super::unix_ms(),
                message,
                data.len(),
            )?;
            changed = true;
            tx.execute(
                "UPDATE archive_messages SET child_session_id=$2 WHERE sequence=$1",
                params![seq, child.session_id],
            )?;
            super::conversation_order::track(&tx, id, &child.session_id, mid, seq)?;
        }
        if child.complete {
            tx.execute("UPDATE archive_subagents SET complete=true,title=$3 WHERE command_id=$1 AND session_id=$2",
                params![key,child.session_id,child.title])?;
        }
        if visible_subagent_change(complete, child.complete, changed) {
            event(&tx, "archive.subagents", id.to_string(), &Revision(1))?;
        }
        tx.commit()?;
        Ok(complete || child.complete)
    }

    pub fn subagents(
        &self,
        id: CommandId,
        after: Option<String>,
    ) -> Result<factory_protocol::subagents::SubagentPage> {
        use factory_protocol::subagents::SubagentPage;
        if after.as_deref().is_some_and(|s| !valid_child_session_id(s)) {
            return Err(StoreError::Invalid("Invalid subagent cursor"));
        }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let (root, sources) = super::session_navigation::family_sources(&tx, id)?;
        let latest = super::session_navigation::LATEST_SUBAGENTS;
        let (count, working) = tx.query_row(
            &format!(
                "{latest} SELECT count(*),
            count(*) FILTER(WHERE native_status='working') FROM latest"
            ),
            params![sources],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let mut stmt = tx.prepare(&format!("{latest} SELECT session_id,parent_session_id,title,complete,
            native_status,started_ms,ended_ms FROM latest WHERE session_id>$2 ORDER BY session_id LIMIT 33"))?;
        let mut entries = stmt
            .query_map(
                params![sources, after.as_deref().unwrap_or("")],
                super::session_navigation::subagent_row,
            )?
            .collect::<pg::Result<Vec<_>>>()?;
        let more = entries.len() > 32;
        entries.truncate(32);
        let next_after = if more {
            entries.last().map(|s| s.session_id.clone())
        } else {
            None
        };
        let mut stmt=tx.prepare("SELECT id,session_id,command,status,''::bytea AS output,started_ms,ended_ms,directory,output_cursor,output_size,observed_ms,revision FROM native_shells
            WHERE root_command_id=$1 AND status='running' ORDER BY started_ms,id")?;
        let shells = stmt
            .query_map([root.to_string()], super::session_navigation::shell_row)?
            .collect::<pg::Result<Vec<_>>>()?;
        Ok(SubagentPage {
            main_session_id: agent_session_id(root),
            count,
            working,
            entries,
            next_after,
            shells,
        })
    }
    pub fn report_archive(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: ReportArchive,
    ) -> Result<ArchiveStatus> {
        let encoded = serde_json::to_vec(&body.batch)?;
        if encoded.len() > 8 * 1024 * 1024
            || body.batch.messages.len() > 128
            || body
                .batch
                .messages
                .iter()
                .filter(|m| m["type"] != factory_core::conversation_order::BODY_REFERENCE)
                .count()
                > 16
            || body.batch.revision == 0
            || body.batch.revision > i64::MAX as u64
            || body.batch.captured_unix_ms > i64::MAX as u64
        {
            return Err(StoreError::Invalid("Invalid archive batch"));
        }
        let fingerprint = format!("{:x}", Sha256::digest(&encoded));
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let command = super::work::command_access(&tx, id, runner, body.ownership_epoch, true)?;
        if super::termination::load(&tx, id)?.is_some_and(|t| t.state == TerminationState::Stopped)
        {
            return Err(StoreError::WorkConflict);
        }
        let batch = body.batch;
        if command.kind != CommandKind::RunAgent
            || command.state == CommandState::Pending
            || super::project_agents::deleting(&tx, command.session_root())?
            || batch.session_id != command.session_id()
        {
            return Err(StoreError::WorkConflict);
        }
        let previous = if let Some((hash, status)) =
            super::archive_state_storage::status_with_fingerprint(&tx, id)?
        {
            if status.revision == batch.revision && hash == fingerprint {
                return Ok(status);
            }
            Some(status)
        } else {
            None
        };
        let retained_revision = if previous.is_none() {
            tx.query_row(
                "SELECT sample_revision FROM archive_messages
                 WHERE command_id=$1 AND child_session_id IS NULL ORDER BY sequence DESC LIMIT 1",
                [id.to_string()],
                |row| row.get::<_, u64>(0),
            )
            .optional()?
        } else {
            None
        };
        if !archive_revision_allowed(previous.as_ref(), batch.revision, retained_revision) {
            return Err(StoreError::WorkConflict);
        }
        let mut seen = std::collections::HashSet::new();
        let mut messages = batch.messages;
        for message in &messages {
            let message_id = message["id"]
                .as_str()
                .ok_or(StoreError::Invalid("Archive message ID missing"))?;
            line(message_id, 200)?;
            if !seen.insert(message_id)
                || message
                    .get("sessionID")
                    .is_some_and(|v| v != &batch.session_id)
            {
                return Err(StoreError::Invalid("Foreign or duplicate archive message"));
            }
        }
        let (mut content_changed, fingerprints) =
            super::conversation_order::capture_batch(&tx, id, &mut messages)?;
        let references = references::resolve(&tx, command.session_root(), id, &messages)?;
        let mut changed = Vec::new();
        let mut bodies = Vec::new();
        for message in &messages {
            let message_id = message["id"]
                .as_str()
                .ok_or(StoreError::Invalid("Archive message ID missing"))?;
            if let Some((_, hash, size)) = references.get(message_id) {
                if fingerprints.get(message_id) != Some(hash) {
                    changed.push((message_id, hash.clone(), message, *size));
                    bodies.push(None);
                }
                continue;
            }
            let data = serde_json::to_vec(message)?;
            let hash = format!("{:x}", Sha256::digest(&data));
            if fingerprints.get(message_id) != Some(&hash) {
                changed.push((message_id, hash, message, data.len()));
                bodies.push(Some(bytes::Bytes::from(data)));
            }
        }
        let mut sequences = Vec::new();
        if !changed.is_empty() {
            sequences = super::structured_storage::insert_archive_batch(
                &tx,
                id,
                batch.revision,
                batch.captured_unix_ms,
                &changed,
                &references,
            )?;
            tx.execute("INSERT INTO archive_conversation_messages(command_id,child_id,message_id,identity_sequence,content_sequence)
                SELECT command_id,'',message_id,sequence,sequence FROM archive_messages WHERE sequence=ANY($1::text[]::bigint[])
                ON CONFLICT(command_id,child_id,message_id) DO UPDATE SET content_sequence=excluded.content_sequence",
                [sequences.iter().map(ToString::to_string).collect::<Vec<_>>()])?;
            content_changed = true;
        }
        if content_changed {
            super::conversation_order::publications(&tx, &command.session_root().to_string())?;
        }
        if command.state == CommandState::Accepted && command.session_root() == id {
            super::routing::save_streamed_title(&tx, id, &messages)?;
        }
        let status = ArchiveStatus {
            session_id: batch.session_id,
            revision: batch.revision,
            captured_unix_ms: batch.captured_unix_ms,
            final_scan_complete: batch.final_scan_complete,
        };
        super::archive_state_storage::save_status(&tx, id, &fingerprint, &status)?;
        if let Some(revision) = archive_notification(&status, content_changed) {
            event(&tx, "archive.updated", id.to_string(), &revision)?;
        }
        tx.commit()?;
        // Feed readers still select visibility and fingerprints in their own
        // snapshot. Reuse the exact bytes hashed above only after commit.
        if !sequences.is_empty() {
            if let Ok(cache) = self.4.lock().map(|state| state.archive_bodies.clone()) {
                cache.committed(
                    sequences,
                    changed.into_iter().map(|(_, hash, _, _)| hash),
                    bodies,
                );
            }
        }
        Ok(status)
    }
    pub fn archive(&self, id: CommandId, after: u64, through: Option<u64>) -> Result<ArchivePage> {
        self.archive_page(id, after, through, None, false)
    }

    pub(crate) fn archive_page(
        &self,
        id: CommandId,
        after: u64,
        through: Option<u64>,
        owner: Option<(RunnerId, u64)>,
        supplement_only: bool,
    ) -> Result<ArchivePage> {
        if after > i64::MAX as u64 {
            return Err(StoreError::Invalid("Invalid archive cursor"));
        }
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        if let Some((runner, epoch)) = owner {
            super::work::command_access(&tx, id, runner, epoch, false)?;
        } else if !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM commands WHERE id=$1)",
            [id.to_string()],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(StoreError::NotFound);
        }
        let status = super::archive_state_storage::status(&tx, id)?;
        let ceiling = through.unwrap_or_else(|| status.as_ref().map_or(0, |s| s.revision));
        if ceiling > i64::MAX as u64 {
            return Err(StoreError::Invalid("Invalid archive revision"));
        }
        let mut stmt = tx.prepare(
            "SELECT sequence,sample_revision,captured_unix_ms,fingerprint,estimated_bytes
            FROM archive_messages WHERE command_id=$1 AND child_session_id IS NULL AND sequence>$2
            AND sample_revision<=$3 AND (NOT $5 OR body_sequence IS NULL)
            ORDER BY sequence NULLS FIRST LIMIT $4",
        )?;
        let limit = if owner.is_some() { 128i64 } else { 1 };
        let mut headers = stmt
            .query_map(
                params![id.to_string(), after, ceiling, limit, supplement_only],
                |r| {
                    Ok((
                        r.get::<_, u64>(0)?,
                        r.get::<_, u64>(1)?,
                        r.get::<_, u64>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, u64>(4)?,
                    ))
                },
            )?
            .collect::<pg::Result<Vec<_>>>()?;
        headers.truncate(archive_prefix(headers.iter().map(|row| row.4)));
        let cache = self
            .4
            .lock()
            .map_err(|_| StoreError::Internal)?
            .archive_bodies
            .clone();
        let mut bodies = cache.load(&tx, headers.iter().map(|row| (row.0, row.3.clone())))?;
        let mut page = ArchivePage {
            termination: super::termination::load(&tx, id)?,
            status,
            entries: Vec::new(),
            next_after: after,
        };
        for (sequence, sample_revision, captured_unix_ms, _, _) in headers {
            page.next_after = sequence;
            page.entries.push(ArchivedMessage {
                sequence,
                sample_revision,
                captured_unix_ms,
                message: bodies.remove(&sequence).ok_or(StoreError::Internal)?,
            });
        }
        Ok(page)
    }
}

pub(super) fn valid_child_session_id(value: &str) -> bool {
    value.starts_with("ses_")
        && value.len() > 4
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
