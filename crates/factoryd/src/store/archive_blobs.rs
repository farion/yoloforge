use super::*;

fn hash(value: &str) -> Result<()> {
    if value.len() != 64
        || !value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err(StoreError::Invalid("Invalid archive blob digest"));
    }
    Ok(())
}
impl Store {
    pub fn report_archive_blob(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: ReportArchiveBlob,
    ) -> Result<ArchiveBlobProgress> {
        let chunk = body.chunk;
        let file = &chunk.file;
        hash(&file.sha256)?;
        for (value, max) in [
            (&file.uri, 8192),
            (&file.name, 1024),
            (&file.mime, 200),
            (&file.message_id, 200),
        ] {
            line(value, max)?;
        }
        if file.bytes == 0
            || file.bytes > ARCHIVE_BLOB_LIMIT
            || file.source_revision == 0
            || file.source_revision > i64::MAX as u64
            || !chunk.offset.is_multiple_of(ARCHIVE_CHUNK_LIMIT as u64)
        {
            return Err(StoreError::Invalid("Invalid archive blob bounds"));
        }
        let bytes = chunk.bytes().map_err(StoreError::Invalid)?;
        let end = chunk
            .offset
            .checked_add(bytes.len() as u64)
            .ok_or(StoreError::Invalid("Invalid chunk offset"))?;
        if end > file.bytes || (end != file.bytes && bytes.len() != ARCHIVE_CHUNK_LIMIT) {
            return Err(StoreError::Invalid("Invalid chunk boundary"));
        }
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let command = super::work::command_access(&tx, id, runner, body.ownership_epoch, true)?;
        if command.kind != CommandKind::RunAgent
            || command.state == CommandState::Pending
            || super::project_agents::deleting(&tx, command.session_root())?
            || super::termination::load(&tx, id)?
                .is_some_and(|v| v.state == TerminationState::Stopped)
        {
            return Err(StoreError::WorkConflict);
        }
        let known_revision = super::archive_state_storage::status(&tx, id)?.map(|s| s.revision);
        if known_revision.is_none_or(|v| file.source_revision > v) {
            return Err(StoreError::WorkConflict);
        }
        // Supplemental bytes must correspond to an already archived typed URI,
        // never an arbitrary file claimed independently of the conversation.
        let latest_seq: Option<u64> = tx.query_row(
            "SELECT COALESCE(body_sequence,sequence) FROM archive_messages WHERE command_id=$1 AND message_id=$2 AND sample_revision<=$3
             ORDER BY sequence DESC NULLS LAST LIMIT 1",
            params![id.to_string(), file.message_id, file.source_revision],
            |r| r.get(0),
        ).optional()?;
        let Some(latest_seq) = latest_seq else {
            return Err(StoreError::WorkConflict);
        };
        let referenced: bool = tx.query_row(
            &super::structured_storage::archive_file_reference_query(),
            params![latest_seq, file.uri.as_bytes().to_vec()],
            |r| r.get(0),
        )?;
        if !referenced {
            return Err(StoreError::WorkConflict);
        }
        let (received, complete) = if let Some((saved, received, complete)) =
            super::archive_state_storage::blob_progress(&tx, id, &file.sha256)?
        {
            if saved != *file {
                return Err(StoreError::RequestConflict);
            }
            (received, complete)
        } else {
            let (count, total): (u64, u64) = tx.query_row(
                "SELECT count(*),coalesce(sum(bytes),0)::bigint FROM archive_blobs WHERE command_id=$1",
                [id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if count >= 16 || total + file.bytes > 256 * 1024 * 1024 {
                return Err(StoreError::Invalid("Command archive blob budget exceeded"));
            }
            super::archive_state_storage::insert_blob(&tx, id, file)?;
            (0, false)
        };
        if chunk.offset < received {
            let previous:Option<Vec<u8>>=tx.query_row("SELECT data FROM archive_blob_chunks WHERE command_id=$1 AND sha256=$2 AND \"offset\"=$3",params![id.to_string(),file.sha256,chunk.offset],|r|r.get(0)).optional()?;
            if previous.as_ref() != Some(&bytes) {
                return Err(StoreError::RequestConflict);
            }
            return Ok(ArchiveBlobProgress {
                next_offset: received,
                complete,
            });
        }
        if chunk.offset != received || complete {
            return Err(StoreError::WorkConflict);
        }
        tx.execute(
            "INSERT INTO archive_blob_chunks(command_id,sha256,\"offset\",data) VALUES($1,$2,$3,$4)",
            params![id.to_string(), file.sha256, chunk.offset, bytes],
        )?;
        let complete = end == file.bytes;
        if complete {
            let mut digest = Sha256::new();
            let mut statement=tx.prepare("SELECT data FROM archive_blob_chunks WHERE command_id=$1 AND sha256=$2 ORDER BY \"offset\" NULLS FIRST")?;
            let rows = statement.query_map(params![id.to_string(), file.sha256], |r| {
                r.get::<_, Vec<u8>>(0)
            })?;
            for row in rows {
                digest.update(row?);
            }
            if format!("{:x}", digest.finalize()) != file.sha256 {
                return Err(StoreError::Invalid("Archive blob digest mismatch"));
            }
        }
        tx.execute(
            "UPDATE archive_blobs SET received=$3,complete=$4 WHERE command_id=$1 AND sha256=$2",
            params![id.to_string(), file.sha256, end, complete],
        )?;
        if complete {
            event(&tx, "archive.file", id.to_string(), file)?;
        }
        tx.commit()?;
        Ok(ArchiveBlobProgress {
            next_offset: end,
            complete,
        })
    }

    pub fn archive_blobs(&self, id: CommandId, through: Option<u64>) -> Result<ArchiveBlobIndex> {
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        Ok(ArchiveBlobIndex {
            files: super::archive_state_storage::completed_blobs(&db, id, through)?,
        })
    }
    pub fn archive_blob_chunk(
        &self,
        id: CommandId,
        sha256: &str,
        offset: u64,
    ) -> Result<ArchiveBlobChunk> {
        hash(sha256)?;
        if offset > ARCHIVE_BLOB_LIMIT || !offset.is_multiple_of(ARCHIVE_CHUNK_LIMIT as u64) {
            return Err(StoreError::Invalid("Invalid chunk offset"));
        }
        let mut db_lease = self.0.read().map_err(|_| StoreError::Internal)?;
        let db = db_lease
            .read_transaction()
            .map_err(|_| StoreError::Internal)?;
        let (file, bytes) = super::archive_state_storage::completed_chunk(&db, id, sha256, offset)?
            .ok_or(StoreError::NotFound)?;
        Ok(ArchiveBlobChunk::new(file, offset, &bytes))
    }
}
