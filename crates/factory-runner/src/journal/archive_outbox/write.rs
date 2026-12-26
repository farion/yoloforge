use super::*;

pub(super) fn save_cursor(tx: &Transaction<'_>, record: &Record) -> Result<()> {
    let cursor = &record.archive;
    tx.execute(
        "INSERT INTO archive_cursors(
            command_id,native_archived,supplement_scan_complete,supplement_after,
            retry_after_ms,backfill_failures,backfill_error,revision,\"next\",
            final_scan,native_final_page_queued,finished)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)
         ON CONFLICT(command_id) DO UPDATE SET
            native_archived=excluded.native_archived,
            supplement_scan_complete=excluded.supplement_scan_complete,
            supplement_after=excluded.supplement_after,
            retry_after_ms=excluded.retry_after_ms,
            backfill_failures=excluded.backfill_failures,
            backfill_error=excluded.backfill_error,
            revision=excluded.revision,
            \"next\"=excluded.\"next\",
            final_scan=excluded.final_scan,
            native_final_page_queued=excluded.native_final_page_queued,
            finished=excluded.finished",
        params![
            record.command.id.to_string(),
            i64::from(cursor.native_archived),
            i64::from(cursor.supplement_scan_complete),
            exact(cursor.supplement_after),
            ordered(cursor.retry_after_ms),
            i64::from(cursor.backfill_failures),
            cursor.backfill_error,
            exact(cursor.revision),
            cursor.next,
            i64::from(cursor.final_scan),
            i64::from(cursor.native_final_page_queued),
            i64::from(cursor.finished),
        ],
    )?;
    Ok(())
}

/// Wire equality is stricter than Value's numeric equality: -0.0 and +0.0
/// are distinct immutable evidence. Serialization here is memory-only.
pub(super) fn same_batch(left: &ArchiveBatch, right: &ArchiveBatch) -> Result<bool> {
    Ok(serde_json::to_vec(left)? == serde_json::to_vec(right)?)
}

pub(super) fn guard(record: &Record, previous: &Cursor) -> Result<()> {
    if record.inputs_purged {
        return Ok(());
    }
    let id = record.command.id;
    if let Some(old) = &previous.pending {
        match &record.archive.pending {
            Some(new) if same_batch(new, old)? => {}
            Some(new) => {
                ensure!(
                    record.archive.revision >= old.revision,
                    "Command {id}: pending archive revision {} has no Factory receipt before revision {}; restore the original journal",
                    old.revision,
                    new.revision
                );
                ensure!(
                    new.revision > old.revision,
                    "Command {id}: pending archive revision {} was replaced without advancing; restore the original journal",
                    old.revision
                );
            }
            None => ensure!(
                record.archive.revision >= old.revision,
                "Command {id}: pending archive revision {} cannot be discarded before its Factory receipt; restore the original journal",
                old.revision
            ),
        }
    }
    ensure!(
        record.archive.blobs.len() >= previous.blobs.len(),
        "Command {id}: archive blobs cannot be removed; restore the original journal"
    );
    for (position, (old, new)) in previous
        .blobs
        .iter()
        .zip(&record.archive.blobs)
        .enumerate()
    {
        ensure!(
            old.file == new.file && old.path == new.path,
            "Command {id}: archive blob {position} identity changed; restore the original journal"
        );
        ensure!(
            new.offset >= old.offset && new.offset <= new.file.bytes,
            "Command {id}: archive blob {position} progress moved backwards; restore the original journal"
        );
    }
    Ok(())
}

pub(super) fn save_outbox(tx: &Transaction<'_>, record: &Record, previous: &Cursor) -> Result<()> {
    let id = record.command.id;
    let batch = if record.inputs_purged {
        None
    } else {
        record.archive.pending.as_ref()
    };
    let changed = record.inputs_purged
        || match (&previous.pending, batch) {
            (Some(old), Some(new)) => !same_batch(old, new)?,
            (None, None) => false,
            _ => true,
        };
    // Every save writes this slot, including the empty one. The outbox relation
    // therefore participates in the same atomic commit as the command header,
    // and a failed detail write never leaves a partially advanced cursor.
    let (session, revision, captured, final_scan) = match batch {
        Some(batch) => (
            Some(batch.session_id.as_str()),
            Some(exact(batch.revision)),
            Some(exact(batch.captured_unix_ms)),
            Some(i64::from(batch.final_scan_complete)),
        ),
        None => (None, None, None, None),
    };
    tx.execute(
        "INSERT INTO archive_outbox(
            command_id,batch_present,session_id,revision,captured_ms,final_scan_complete)
         VALUES(?1,?2,?3,?4,?5,?6)
         ON CONFLICT(command_id) DO UPDATE SET
            batch_present=excluded.batch_present,session_id=excluded.session_id,
            revision=excluded.revision,captured_ms=excluded.captured_ms,
            final_scan_complete=excluded.final_scan_complete",
        params![
            id.to_string(),
            i64::from(batch.is_some()),
            session,
            revision,
            captured,
            final_scan,
        ],
    )?;
    if !changed {
        return Ok(());
    }
    tx.execute(
        "DELETE FROM archive_native WHERE command_id=?1",
        [id.to_string()],
    )?;
    let Some(batch) = batch else {
        return Ok(());
    };
    let mut native = Vec::with_capacity(batch.messages.len());
    let mut files = Vec::with_capacity(batch.messages.len());
    let mut publications = Vec::with_capacity(batch.messages.len());
    for (ordinal, message) in batch.messages.iter().enumerate() {
        let identity = message
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("#{ordinal}"));
        let unsupported = |error: &dyn std::fmt::Display| {
            anyhow!(
                "Command {id}, message {identity}: {error}; original retained by rollback"
            )
        };
        let mut value = message.clone();
        let object = value
            .as_object_mut()
            .ok_or_else(|| unsupported(&"native archive message is not an object"))?;
        let stored = match object.remove(ARCHIVE_FILES_KEY) {
            None => None,
            Some(raw) => Some(stored_files(&raw).map_err(|error| unsupported(&error))?),
        };
        let is_publication =
            object.get("type").and_then(Value::as_str) == Some(PUBLICATION_ARCHIVE_TYPE);
        let notice = if is_publication {
            Some(publication(id, &value).map_err(|error| unsupported(&error))?)
        } else {
            ensure!(
                object.get("publication").is_none(),
                "native archive message has an unknown publication field"
            );
            NativeArchiveMessage::from_wire(&value).map_err(|error| {
                let context = unsupported(&error).to_string();
                anyhow::Error::new(error).context(context)
            })?;
            None
        };
        native.push(value);
        files.push(stored);
        publications.push(notice);
    }
    save_native(tx, id, &native)?;
    for (ordinal, (files, notice)) in files.into_iter().zip(publications).enumerate() {
        if let Some(files) = files {
            save_attachments(tx, id, ordinal, &files)?;
        }
        if let Some(notice) = notice {
            save_publication(tx, id, ordinal, &notice)?;
        }
    }
    Ok(())
}

pub(super) fn save_blobs(tx: &Transaction<'_>, record: &Record, previous: &Cursor) -> Result<()> {
    let id = record.command.id;
    let id_text = id.to_string();
    if record.inputs_purged {
        tx.execute("DELETE FROM archive_blobs WHERE command_id=?1", [&id_text])?;
        return Ok(());
    }
    for (position, pending) in record.archive.blobs.iter().enumerate() {
        if position < previous.blobs.len() {
            if previous.blobs[position].offset != pending.offset {
                let changed = tx.execute(
                    "UPDATE archive_blobs SET received=?3 WHERE command_id=?1 AND position=?2",
                    params![id_text, position as i64, ordered(pending.offset)],
                )?;
                ensure!(
                    changed == 1,
                    "Command {id}: archive blob {position} disappeared during save"
                );
            }
            continue;
        }
        let file = &pending.file;
        tx.execute(
            "INSERT INTO archive_blobs(
                command_id,position,sha256,bytes,uri,name,mime,message_id,
                source_revision,captured_ms,received,spool_path)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![
                id_text,
                position as i64,
                file.sha256,
                ordered(file.bytes),
                file.uri,
                file.name,
                file.mime,
                file.message_id,
                exact(file.source_revision),
                exact(file.captured_unix_ms),
                ordered(pending.offset),
                pending.path.to_str().context("Non-UTF8 archive spool path")?,
            ],
        )?;
    }
    Ok(())
}

pub(super) fn bind_message_identity(value: &mut Value, message_id: &str) -> Result<()> {
    match value.get("id") {
        Some(existing) => ensure!(
            existing.as_str() == Some(message_id),
            "Message {message_id}: native ID column differs from the outbox identity; restore the original journal"
        ),
        None => {
            value.as_object_mut().context("Native archive message is not an object")?
                .insert("id".into(), Value::String(message_id.into()));
        }
    }
    Ok(())
}

pub(in super::super) fn save(tx: &Transaction<'_>, record: &Record) -> Result<()> {
    let id = record.command.id;
    let previous = load(tx, id)?;
    guard(record, &previous)?;
    save_cursor(tx, record)?;
    save_outbox(tx, record, &previous)?;
    save_blobs(tx, record, &previous)?;
    Ok(())
}
