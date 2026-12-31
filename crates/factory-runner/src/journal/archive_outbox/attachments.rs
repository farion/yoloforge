use super::*;

pub(super) fn presence(value: Option<&Value>) -> u8 {
    match value {
        None => 0,
        Some(Value::Null) => 1,
        Some(_) => 2,
    }
}

pub(super) fn stored_files(raw: &Value) -> Result<Vec<StoredFile>> {
    let files: Vec<ArchiveFile> = serde_json::from_value(raw.clone())
        .context("unsupported __yoloforge_files_v1 entry; add a typed attachment adapter")?;
    let array = raw
        .as_array()
        .context("__yoloforge_files_v1 is not an array")?;
    ensure!(
        array.len() == files.len(),
        "__yoloforge_files_v1 length changed while decoding"
    );
    array
        .iter()
        .zip(files)
        .map(|(raw, file)| {
            let raw = raw
                .as_object()
                .context("__yoloforge_files_v1 entry is not an object")?;
            let sha256_state = presence(raw.get("sha256"));
            let data_state = presence(raw.get("data"));
            ensure!(
                (sha256_state == 2) == file.sha256.is_some(),
                "__yoloforge_files_v1 sha256 presence differs"
            );
            ensure!(
                (data_state == 2) == file.data.is_some(),
                "__yoloforge_files_v1 data presence differs"
            );
            Ok(StoredFile {
                file,
                sha256_state,
                data_state,
            })
        })
        .collect()
}

pub(super) fn save_attachments(
    tx: &Transaction<'_>,
    command: CommandId,
    ordinal: usize,
    files: &[StoredFile],
) -> Result<()> {
    let id = command.to_string();
    let ordinal = ordinal as i64;
    tx.execute(
        "INSERT INTO archive_native_attachments(command_id,message_ordinal,item_count) VALUES(?1,?2,?3)",
        params![id, ordinal, files.len() as i64],
    )?;
    for (position, stored) in files.iter().enumerate() {
        let file = &stored.file;
        tx.execute(
            "INSERT INTO archive_native_attachment_entries(
                command_id,message_ordinal,position,uri,name,mime,status,
                sha256_state,sha256,data_state,data) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                id,
                ordinal,
                position as i64,
                file.uri,
                file.name,
                file.mime,
                file.status,
                stored.sha256_state as i64,
                if stored.sha256_state == 2 {
                    file.sha256.as_deref()
                } else {
                    None
                },
                stored.data_state as i64,
                if stored.data_state == 2 {
                    file.data.as_deref()
                } else {
                    None
                },
            ],
        )?;
    }
    Ok(())
}

/// Two queries for every attachment of the command, grouped per message in
/// the application. Never one lookup per message.
pub(super) fn load_attachments(
    db: &Connection,
    command: CommandId,
) -> Result<BTreeMap<i64, Value>> {
    let id = command.to_string();
    let mut header = db.prepare(
        "SELECT message_ordinal,item_count FROM archive_native_attachments
         WHERE command_id=?1 ORDER BY message_ordinal",
    )?;
    let headers = header
        .query_map([&id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut counts = BTreeMap::new();
    for (ordinal, count) in headers {
        ensure!(
            count >= 0,
            "Command {command}, message ordinal {ordinal}: negative attachment count"
        );
        ensure!(
            counts.insert(ordinal, count as usize).is_none(),
            "Command {command}, message ordinal {ordinal}: duplicate attachment header; restore the original journal"
        );
    }
    let mut entries = db.prepare(
        "SELECT message_ordinal,position,uri,name,mime,status,sha256_state,sha256,data_state,data
         FROM archive_native_attachment_entries
         WHERE command_id=?1 ORDER BY message_ordinal,position",
    )?;
    let rows = entries
        .query_map([&id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, i64>(8)?,
                row.get::<_, Option<String>>(9)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut grouped: BTreeMap<i64, Vec<_>> = BTreeMap::new();
    for row in rows {
        grouped.entry(row.0).or_default().push(row);
    }
    let mut out = BTreeMap::new();
    for (ordinal, count) in counts {
        let rows = grouped.remove(&ordinal).unwrap_or_default();
        ensure!(
            rows.len() == count,
            "Command {command}, message ordinal {ordinal}: attachment count differs; restore the original journal"
        );
        let mut files = Vec::with_capacity(rows.len());
        for (_, position, uri, name, mime, status, sha256_state, sha256, data_state, data) in rows {
            ensure!(
                position == files.len() as i64,
                "Command {command}, message ordinal {ordinal}: attachment order gap; restore the original journal"
            );
            let mut entry = Map::new();
            entry.insert("uri".into(), Value::String(uri));
            entry.insert("name".into(), Value::String(name));
            entry.insert("mime".into(), Value::String(mime));
            entry.insert("status".into(), Value::String(status));
            match sha256_state {
                0 => {}
                1 => {
                    entry.insert("sha256".into(), Value::Null);
                }
                2 => {
                    entry.insert(
                        "sha256".into(),
                        Value::String(sha256.context("Attachment sha256 missing")?),
                    );
                }
                other => bail!("Unknown attachment sha256 presence {other}"),
            }
            match data_state {
                0 => {}
                1 => {
                    entry.insert("data".into(), Value::Null);
                }
                2 => {
                    entry.insert(
                        "data".into(),
                        Value::String(data.context("Attachment data missing")?),
                    );
                }
                other => bail!("Unknown attachment data presence {other}"),
            }
            files.push(Value::Object(entry));
        }
        let value = Value::Array(files);
        serde_json::from_value::<Vec<ArchiveFile>>(value.clone()).with_context(|| {
            format!("Command {command}, message ordinal {ordinal}: unsupported stored attachment")
        })?;
        out.insert(ordinal, value);
    }
    ensure!(
        grouped.is_empty(),
        "Command {command}: attachment entries without a header; restore the original journal"
    );
    Ok(out)
}
