use super::*;

pub(super) fn load_cursor_row(db: &Connection, id: CommandId) -> Result<Option<Cursor>> {
    type Raw = (
        i64,
        i64,
        String,
        String,
        i64,
        String,
        String,
        Option<String>,
        i64,
        i64,
        i64,
    );
    let raw: Option<Raw> = db
        .query_row(
            "SELECT native_archived,supplement_scan_complete,supplement_after,retry_after_ms,
                backfill_failures,backfill_error,revision,\"next\",final_scan,
                native_final_page_queued,finished
             FROM archive_cursors WHERE command_id=?1",
            [id.to_string()],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                    row.get(9)?,
                    row.get(10)?,
                ))
            },
        )
        .optional()?;
    let Some((
        native_archived,
        supplement_scan_complete,
        supplement_after,
        retry_after_ms,
        backfill_failures,
        backfill_error,
        revision,
        next,
        final_scan,
        native_final_page_queued,
        finished,
    )) = raw
    else {
        return Ok(None);
    };
    Ok(Some(Cursor {
        native_archived: native_archived != 0,
        blobs: Vec::new(),
        supplement_scan_complete: supplement_scan_complete != 0,
        supplement_after: parse_u64(&supplement_after, "supplement cursor")?,
        retry_after_ms: parse_u64(&retry_after_ms, "archive retry time")?,
        backfill_failures: u8::try_from(backfill_failures)
            .context("Archive backfill failure count out of range")?,
        backfill_error,
        revision: parse_u64(&revision, "archive revision")?,
        next,
        final_scan: final_scan != 0,
        native_final_page_queued: native_final_page_queued != 0,
        finished: finished != 0,
        pending: None,
    }))
}

pub(super) fn load_blobs(db: &Connection, id: CommandId) -> Result<Vec<Pending>> {
    let mut statement = db.prepare(
        "SELECT position,sha256,bytes,uri,name,mime,message_id,source_revision,
            captured_ms,received,spool_path
         FROM archive_blobs WHERE command_id=?1 ORDER BY position",
    )?;
    let rows = statement
        .query_map([id.to_string()], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
                row.get::<_, String>(10)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut blobs = Vec::with_capacity(rows.len());
    for (
        position,
        sha256,
        bytes,
        uri,
        name,
        mime,
        message_id,
        source_revision,
        captured_ms,
        received,
        spool_path,
    ) in rows
    {
        ensure!(
            position == blobs.len() as i64,
            "Command {id}: archive blob order gap; restore the original journal"
        );
        let blob = Pending {
            file: ArchiveBlob {
                sha256,
                bytes: parse_u64(&bytes, "archive blob size")?,
                uri,
                name,
                mime,
                message_id,
                source_revision: parse_u64(&source_revision, "archive blob source revision")?,
                captured_unix_ms: parse_u64(&captured_ms, "archive blob capture time")?,
            },
            offset: parse_u64(&received, "archive blob progress")?,
            path: spool_path.into(),
        };
        ensure!(
            blob.offset <= blob.file.bytes,
            "Command {id}: archive blob progress exceeds its size; restore the original journal"
        );
        blobs.push(blob);
    }
    Ok(blobs)
}

pub(super) fn load_batch(db: &Connection, id: CommandId) -> Result<Option<ArchiveBatch>> {
    type Raw = (
        i64,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<i64>,
    );
    let raw: Option<Raw> = db
        .query_row(
            "SELECT batch_present,session_id,revision,captured_ms,final_scan_complete
             FROM archive_outbox WHERE command_id=?1",
            [id.to_string()],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let present = raw.as_ref().is_some_and(|row| row.0 != 0);
    if !present {
        let orphan: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM archive_native WHERE command_id=?1)",
            [id.to_string()],
            |row| row.get(0),
        )?;
        ensure!(
            !orphan,
            "Command {id}: native archive messages without an outbox batch; restore the original journal"
        );
        return Ok(None);
    }
    let (_, session_id, revision, captured_ms, final_scan_complete) =
        raw.context("Outbox batch header disappeared")?;
    let (session_id, revision, captured_ms, final_scan_complete) = (
        session_id.context("Outbox session missing")?,
        revision.context("Outbox revision missing")?,
        captured_ms.context("Outbox capture time missing")?,
        final_scan_complete.context("Outbox final scan state missing")?,
    );
    // Every relation is read once for the whole command and grouped per
    // message here; nothing below issues a per-message query.
    let native = load_native(db, id)?;
    let mut attachments = load_attachments(db, id)?;
    let mut publications = load_publications(db, id)?;
    let mut messages = Vec::with_capacity(native.len());
    for (index, row) in native.into_iter().enumerate() {
        ensure!(
            row.ordinal == index as i64,
            "Command {id}: native archive message order gap at ordinal {}; restore the original journal",
            row.ordinal
        );
        let mut message = row.value;
        let identity = message
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("#{index}"));
        let publication_receipt = publications.remove(&row.ordinal);
        let attachments = attachments.remove(&row.ordinal);
        let is_publication =
            message.get("type").and_then(Value::as_str) == Some(PUBLICATION_ARCHIVE_TYPE);
        match publication_receipt {
            Some(notice) => {
                ensure!(
                    is_publication,
                    "Command {id}, message {identity}: publication receipt attached to a native message; restore the original journal"
                );
                message
                    .as_object_mut()
                    .context("Native archive message is not an object")?
                    .insert("publication".into(), serde_json::to_value(&notice)?);
                publication(id, &message).map_err(|error| {
                    anyhow!(
                        "Command {id}, message {identity}: {error}; restore the original journal"
                    )
                })?;
            }
            None => {
                ensure!(
                    !is_publication,
                    "Command {id}, message {identity}: publication receipt missing; restore the original journal"
                );
                NativeArchiveMessage::from_wire(&message).map_err(|error| {
                    anyhow!(
                        "Command {id}, message {identity}: {error}; restore the original journal"
                    )
                })?;
            }
        }
        if let Some(files) = attachments {
            message
                .as_object_mut()
                .context("Native archive message is not an object")?
                .insert(ARCHIVE_FILES_KEY.into(), files);
        }
        messages.push(message);
    }
    ensure!(
        attachments.is_empty() && publications.is_empty(),
        "Command {id}: archive augmentation without a message; restore the original journal"
    );
    Ok(Some(ArchiveBatch {
        session_id,
        revision: parse_u64(&revision, "outbox revision")?,
        captured_unix_ms: parse_u64(&captured_ms, "outbox capture time")?,
        final_scan_complete: final_scan_complete != 0,
        messages,
    }))
}

pub(in super::super) fn load(db: &Connection, id: CommandId) -> Result<Cursor> {
    let Some(mut cursor) = load_cursor_row(db, id)? else {
        return Ok(Cursor::default());
    };
    cursor.blobs = load_blobs(db, id)?;
    cursor.pending = load_batch(db, id)?;
    Ok(cursor)
}
