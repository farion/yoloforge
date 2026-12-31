use super::*;
use factory_protocol::subagents::*;

mod scan;

impl Store {
    pub fn scan_subagent(
        &self,
        runner: RunnerId,
        id: CommandId,
        page: SubagentScanPage,
    ) -> Result<Vec<SubagentFileRef>> {
        let SubagentScanPage {
            ownership_epoch,
            child,
            messages,
            message_count,
            verify_only,
        } = page;
        if !super::archive::valid_child_session_id(&child.session_id)
            || !super::archive::valid_child_session_id(&child.parent_session_id)
            || child.session_id == child.parent_session_id
            || child.title.len() > 2048
            || messages.len() > 16
            || serde_json::to_vec(&messages)?.len() > 8 * 1024 * 1024
        {
            return Err(StoreError::Invalid("Invalid child scan"));
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let command = super::work::command(&tx, id, runner, ownership_epoch)?;
        let root = command.session_root().to_string();
        let key = id.to_string();
        let sid = &child.session_id;
        if command.kind != CommandKind::RunAgent
            || command.state == CommandState::Pending
            || sid == &command.session_id()
            || super::termination::load(&tx, id)?
                .is_some_and(|t| t.state == TerminationState::Stopped)
        {
            return Err(StoreError::WorkConflict);
        }
        if child.parent_session_id!=command.session_id() && !tx.query_row("SELECT EXISTS(SELECT 1 FROM archive_subagents WHERE command_id=$1 AND session_id=$2)",
            params![key,child.parent_session_id],|r|r.get::<_,bool>(0))? { return Err(StoreError::WorkConflict); }
        if !verify_only {
            tx.execute("INSERT INTO archive_subagents(command_id,session_id,parent_session_id,title) VALUES($1,$2,$3,$4)
                ON CONFLICT DO NOTHING",params![key,sid,child.parent_session_id,child.title])?;
        }
        let (parent,verified):(String,bool)=tx.query_row("SELECT parent_session_id,verified_scan FROM archive_subagents WHERE command_id=$1 AND session_id=$2 FOR UPDATE",
            params![key,sid],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or(StoreError::WorkConflict)?;
        if parent != child.parent_session_id {
            return Err(StoreError::WorkConflict);
        }
        let mut scan = scan::Scan::new(verified, verify_only)?;
        let mut ids = Vec::new();
        let mut messages = messages;
        for message in &mut messages {
            super::conversation_order::capture(&tx, id, sid, message)?;
        }
        for message in &messages {
            let mid = message["id"]
                .as_str()
                .ok_or(StoreError::Invalid("Missing message identity"))?;
            line(mid, 200)?;
            if ids.iter().any(|id| id == mid)
                || message.get("sessionID").is_some_and(|v| v != sid)
                || message["type"] == PUBLICATION_ARCHIVE_TYPE
                || message.get(ARCHIVE_FILES_KEY).is_some()
            {
                return Err(StoreError::Invalid("Foreign child message"));
            }
            ids.push(mid.to_owned());
            let raw = serde_json::to_vec(message)?;
            let digest = format!("{:x}", Sha256::digest(&raw));
            let prior: Option<(u64, Option<String>)> = tx
                .query_row(
                    "SELECT sequence,native_fingerprint FROM archive_messages
                WHERE command_id=$1 AND child_session_id=$2 AND message_id=$3",
                    params![key, sid, mid],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let seq = match scan
                .message(prior.as_ref().map(|(_, hash)| hash.as_deref()), &digest)?
            {
                scan::MessageWrite::Replay => continue,
                scan::MessageWrite::AttachNative => {
                    let seq = prior.as_ref().ok_or(StoreError::Internal)?.0;
                    let mut old =
                        super::structured_storage::archive_messages_by_sequences(&tx, &[seq])?
                            .remove(&seq)
                            .ok_or(StoreError::Internal)?;
                    old.as_object_mut()
                        .ok_or(StoreError::Internal)?
                        .remove(ARCHIVE_FILES_KEY);
                    if &old != message {
                        return Err(StoreError::WorkConflict);
                    }
                    seq
                }
                scan::MessageWrite::Insert => super::structured_storage::insert_archive_message(
                    &tx,
                    id,
                    mid,
                    &digest,
                    1,
                    super::super::unix_ms(),
                    message,
                    raw.len(),
                )?,
            };
            tx.execute("UPDATE archive_messages SET child_session_id=$2,native_fingerprint=$3 WHERE sequence=$1",params![seq,sid,digest])?;
            super::conversation_order::track(&tx, id, sid, mid, seq)?;
            for (uri, name, mime) in child_file_references(message)? {
                tx.execute("INSERT INTO archive_subagent_asset_requirements(sequence,uri,name,mime) VALUES($1,$2,$3,$4)",params![seq,uri,name,mime])?;
            }
        }
        let mut stmt=tx.prepare("SELECT m.message_id,f.uri,f.name,f.mime FROM archive_messages m JOIN archive_subagent_asset_requirements f ON f.sequence=m.sequence
            WHERE m.command_id=$1 AND m.child_session_id=$2 AND m.message_id=ANY($3::text[])
              AND NOT EXISTS(SELECT 1 FROM archive_subagent_asset_links l WHERE l.root_command_id=$4 AND l.session_id=$2 AND l.message_id=m.message_id AND l.native_fingerprint=m.native_fingerprint AND l.uri=f.uri)")?;
        let missing = stmt
            .query_map(params![key, sid, ids, root], |r| {
                Ok(SubagentFileRef {
                    message_id: r.get(0)?,
                    uri: r.get(1)?,
                    name: r.get(2)?,
                    mime: r.get(3)?,
                })
            })?
            .collect::<pg::Result<Vec<_>>>()?;
        drop(stmt);
        if let Some(count) = message_count {
            let archived:u64=tx.query_row("SELECT count(*) FROM archive_messages WHERE command_id=$1 AND child_session_id=$2 AND native_fingerprint IS NOT NULL",
                params![key,sid],|r|r.get(0))?;
            let complete:bool=tx.query_row("SELECT NOT EXISTS(SELECT 1 FROM archive_messages m JOIN archive_subagent_asset_requirements f ON f.sequence=m.sequence
                WHERE m.command_id=$1 AND m.child_session_id=$2 AND NOT EXISTS(SELECT 1 FROM archive_subagent_asset_links l
                WHERE l.root_command_id=$3 AND l.session_id=$2 AND l.message_id=m.message_id AND l.native_fingerprint=m.native_fingerprint AND l.uri=f.uri))",
                params![key,sid,root],|r|r.get(0))?;
            scan.finish(archived, count, complete)?;
        }
        match scan.receipt(verified, message_count.is_some()) {
            scan::Receipt::Complete(complete) => {
                tx.execute("UPDATE archive_subagents SET complete=true,verified_scan=$3 WHERE command_id=$1 AND session_id=$2",params![key,sid,complete])?;
            }
            scan::Receipt::Invalidate => {
                tx.execute("UPDATE archive_subagents SET verified_scan=false WHERE command_id=$1 AND session_id=$2",params![key,sid])?;
            }
            scan::Receipt::Keep => {}
        }
        if verify_only && !missing.is_empty() {
            return Err(StoreError::WorkConflict);
        }
        tx.commit()?;
        Ok(missing)
    }

    pub fn report_subagent_asset(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: SubagentAssetChunk,
    ) -> Result<ArchiveBlobProgress> {
        let file = &body.chunk.file;
        let sha = &file.sha256;
        let offset = body.chunk.offset;
        if sha.len() != 64
            || !sha.bytes().all(|b| b.is_ascii_hexdigit())
            || file.bytes == 0
            || file.bytes > ARCHIVE_BLOB_LIMIT
            || !offset.is_multiple_of(ARCHIVE_CHUNK_LIMIT as u64)
            || offset >= file.bytes
        {
            return Err(StoreError::Invalid("Invalid child asset"));
        }
        let bytes = body.chunk.bytes().map_err(StoreError::Invalid)?;
        let end = offset + bytes.len() as u64;
        if end > file.bytes || end < file.bytes && bytes.len() != ARCHIVE_CHUNK_LIMIT {
            return Err(StoreError::Invalid("Invalid child asset chunk boundary"));
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let command = super::work::command(&tx, id, runner, body.ownership_epoch)?;
        let root = command.session_root().to_string();
        let scope = &body.session_id;
        let fingerprint:String=tx.query_row("SELECT m.native_fingerprint FROM archive_messages m JOIN archive_subagent_asset_requirements a ON a.sequence=m.sequence
            WHERE m.command_id=$1 AND m.child_session_id=$2 AND m.message_id=$3 AND a.uri=$4",
            params![id.to_string(),scope,file.message_id,file.uri],|r|r.get(0)).optional()?.ok_or(StoreError::WorkConflict)?;
        tx.execute("INSERT INTO archive_subagent_assets(root_command_id,sha256,bytes,received) VALUES($1,$2,$3,0) ON CONFLICT DO NOTHING",params![root,sha,file.bytes])?;
        let (size,mut received):(u64,u64)=tx.query_row("SELECT bytes,received FROM archive_subagent_assets WHERE root_command_id=$1 AND sha256=$2 FOR UPDATE",
            params![root,sha],|r|Ok((r.get(0)?,r.get(1)?)))?;
        if size != file.bytes || offset > received {
            return Err(StoreError::WorkConflict);
        }
        if offset < received {
            let previous:Vec<u8>=tx.query_row("SELECT content FROM archive_subagent_asset_chunks WHERE root_command_id=$1 AND sha256=$2 AND chunk_offset=$3",
                params![root,sha,offset],|r|r.get(0))?;
            if previous != bytes {
                return Err(StoreError::RequestConflict);
            }
        } else {
            tx.execute(
                "INSERT INTO archive_subagent_asset_chunks VALUES($1,$2,$3,$4)",
                params![root, sha, offset, bytes],
            )?;
            received = end;
            if received == size {
                let mut digest = Sha256::new();
                let mut stmt=tx.prepare("SELECT content FROM archive_subagent_asset_chunks WHERE root_command_id=$1 AND sha256=$2 ORDER BY chunk_offset")?;
                for bytes in stmt.query_map(params![root, sha], |r| r.get::<_, Vec<u8>>(0))? {
                    digest.update(bytes?);
                }
                if format!("{:x}", digest.finalize()) != *sha {
                    return Err(StoreError::Invalid("Child asset digest differs"));
                }
            }
            tx.execute("UPDATE archive_subagent_assets SET received=$3 WHERE root_command_id=$1 AND sha256=$2",params![root,sha,received])?;
        }
        if received == size {
            tx.execute("INSERT INTO archive_subagent_asset_links(root_command_id,session_id,message_id,uri,native_fingerprint,sha256)
                VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT DO NOTHING",params![root,scope,file.message_id,file.uri,fingerprint,sha])?;
            let linked:String=tx.query_row("SELECT sha256 FROM archive_subagent_asset_links WHERE root_command_id=$1 AND session_id=$2
                AND message_id=$3 AND uri=$4 AND native_fingerprint=$5",params![root,scope,file.message_id,file.uri,fingerprint],|r|r.get(0))?;
            if linked != *sha {
                return Err(StoreError::RequestConflict);
            }
        }
        tx.commit()?;
        Ok(ArchiveBlobProgress {
            next_offset: received,
            complete: received == size,
        })
    }

    pub fn subagent_asset_chunk(
        &self,
        root: CommandId,
        sha: &str,
        offset: u64,
    ) -> Result<ArchiveBlobChunk> {
        if sha.len() != 64
            || !sha.bytes().all(|b| b.is_ascii_hexdigit())
            || offset >= ARCHIVE_BLOB_LIMIT
            || !offset.is_multiple_of(ARCHIVE_CHUNK_LIMIT as u64)
        {
            return Err(StoreError::Invalid("Invalid child asset cursor"));
        }
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let (total,bytes):(u64,Vec<u8>)=db.query_row("SELECT a.bytes,c.content FROM archive_subagent_assets a
            JOIN archive_subagent_asset_chunks c USING(root_command_id,sha256) WHERE a.root_command_id=$1 AND a.sha256=$2 AND c.chunk_offset=$3
            AND a.received=a.bytes",params![root.to_string(),sha,offset],|r|Ok((r.get(0)?,r.get(1)?))).optional()?.ok_or(StoreError::NotFound)?;
        Ok(ArchiveBlobChunk::new(
            ArchiveBlob {
                sha256: sha.into(),
                bytes: total,
                uri: String::new(),
                name: String::new(),
                mime: String::new(),
                message_id: String::new(),
                source_revision: 1,
                captured_unix_ms: 0,
            },
            offset,
            &bytes,
        ))
    }
}

pub(super) fn page_files(
    tx: &Transaction<'_>,
    root: CommandId,
    sequences: &[u64],
) -> Result<Vec<SubagentArchivedFile>> {
    let mut stmt=tx.prepare("SELECT m.message_id,f.uri,f.name,f.mime,a.sha256,a.bytes FROM archive_messages m
        JOIN archive_subagent_asset_requirements f ON f.sequence=m.sequence
        JOIN archive_subagent_asset_links l ON l.root_command_id=$1 AND l.session_id=m.child_session_id
            AND l.message_id=m.message_id AND l.uri=f.uri AND l.native_fingerprint=m.native_fingerprint
        JOIN archive_subagent_assets a ON a.root_command_id=l.root_command_id AND a.sha256=l.sha256
        WHERE m.sequence=ANY($2::bigint[]) ORDER BY m.sequence,f.uri")?;
    let sequences = sequences
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    Ok(stmt
        .query_map(params![root.to_string(), sequences], |r| {
            Ok(SubagentArchivedFile {
                root_command_id: root,
                file: ArchiveBlob {
                    message_id: r.get(0)?,
                    uri: r.get(1)?,
                    name: r.get(2)?,
                    mime: r.get(3)?,
                    sha256: r.get(4)?,
                    bytes: r.get(5)?,
                    source_revision: 1,
                    captured_unix_ms: 0,
                },
            })
        })?
        .collect::<pg::Result<Vec<_>>>()?)
}

fn child_file_references(message: &serde_json::Value) -> Result<Vec<(String, String, String)>> {
    let mut pending = vec![message];
    let mut refs = std::collections::BTreeMap::new();
    while let Some(value) = pending.pop() {
        if let (Some(uri), Some(mime)) = (value["uri"].as_str(), value["mime"].as_str()) {
            if !uri.starts_with("data:") {
                if uri.len() > 2048
                    || mime.len() > 200
                    || uri.chars().chain(mime.chars()).any(char::is_control)
                {
                    return Err(StoreError::Invalid("Invalid subagent attachment reference"));
                }
                let name = value["name"]
                    .as_str()
                    .filter(|n| !n.is_empty())
                    .unwrap_or("attachment.bin")
                    .chars()
                    .take(200)
                    .map(|c| if c.is_control() { '_' } else { c })
                    .collect::<String>();
                refs.entry(uri.to_owned())
                    .or_insert((name, mime.to_owned()));
                if refs.len() > 16 {
                    return Err(StoreError::Invalid(
                        "Too many attachments in a subagent message",
                    ));
                }
            }
        }
        match value {
            serde_json::Value::Object(fields) => pending.extend(fields.values()),
            serde_json::Value::Array(items) => pending.extend(items),
            _ => {}
        }
    }
    Ok(refs
        .into_iter()
        .map(|(uri, (name, mime))| (uri, name, mime))
        .collect())
}
