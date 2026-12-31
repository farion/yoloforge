//! Typed relational storage for `archive_status` and `archive_blobs`.
use super::*;

fn integer(row: &pg::Row, column: &str) -> pg::Result<u64> {
    row.get::<_, String>(column)?
        .parse()
        .map_err(|_| pg::Error::Conversion)
}

pub(super) fn status_with_fingerprint(
    db: &Connection,
    id: CommandId,
) -> Result<Option<(String, ArchiveStatus)>> {
    Ok(db.query_row("SELECT fingerprint,session_id,revision::text AS revision,
        captured_ms::text AS captured_ms,final_scan_complete FROM archive_status WHERE command_id=$1",
        [id.to_string()],|row|Ok((row.get(0)?,ArchiveStatus {
            session_id:row.get("session_id")?,revision:integer(row,"revision")?,
            captured_unix_ms:integer(row,"captured_ms")?,final_scan_complete:row.get("final_scan_complete")?,
        }))).optional()?)
}

pub(super) fn status(db: &Connection, id: CommandId) -> Result<Option<ArchiveStatus>> {
    Ok(status_with_fingerprint(db, id)?.map(|(_, value)| value))
}

pub(super) fn save_status(
    tx: &Transaction<'_>,
    id: CommandId,
    fingerprint: &str,
    value: &ArchiveStatus,
) -> Result<()> {
    tx.execute("INSERT INTO archive_status(command_id,fingerprint,session_id,revision,captured_ms,final_scan_complete)
        VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(command_id) DO UPDATE SET fingerprint=EXCLUDED.fingerprint,
        session_id=EXCLUDED.session_id,revision=EXCLUDED.revision,captured_ms=EXCLUDED.captured_ms,
        final_scan_complete=EXCLUDED.final_scan_complete",
        params![id.to_string(),fingerprint,value.session_id,value.revision,value.captured_unix_ms,value.final_scan_complete])?;
    Ok(())
}

const BLOB_COLUMNS: &str = "b.sha256,b.bytes,b.uri,b.name,b.mime,b.message_id,
    b.source_revision::text AS source_revision,b.captured_ms::text AS captured_ms";

fn blob_row(row: &pg::Row) -> pg::Result<ArchiveBlob> {
    Ok(ArchiveBlob {
        sha256: row.get("sha256")?,
        bytes: row.get("bytes")?,
        uri: row.get("uri")?,
        name: row.get("name")?,
        mime: row.get("mime")?,
        message_id: row.get("message_id")?,
        source_revision: integer(row, "source_revision")?,
        captured_unix_ms: integer(row, "captured_ms")?,
    })
}

pub(super) fn blob_progress(
    db: &Connection,
    id: CommandId,
    sha256: &str,
) -> Result<Option<(ArchiveBlob, u64, bool)>> {
    Ok(db
        .query_row(
            &format!(
                "SELECT {BLOB_COLUMNS},b.received,b.complete<>0 AS is_complete
        FROM archive_blobs b WHERE b.command_id=$1 AND b.sha256=$2"
            ),
            params![id.to_string(), sha256],
            |row| {
                Ok((
                    blob_row(row)?,
                    row.get("received")?,
                    row.get("is_complete")?,
                ))
            },
        )
        .optional()?)
}

pub(super) fn insert_blob(tx: &Transaction<'_>, id: CommandId, file: &ArchiveBlob) -> Result<()> {
    tx.execute("INSERT INTO archive_blobs(command_id,sha256,bytes,uri,name,mime,message_id,source_revision,captured_ms)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        params![id.to_string(),file.sha256,file.bytes,file.uri,file.name,file.mime,
            file.message_id,file.source_revision,file.captured_unix_ms])?;
    Ok(())
}

pub(super) fn completed_blobs(
    db: &Connection,
    id: CommandId,
    through: Option<u64>,
) -> Result<Vec<ArchiveBlob>> {
    let mut statement = db.prepare(&format!(
        "SELECT {BLOB_COLUMNS} FROM archive_blobs b
        WHERE b.command_id=$1 AND b.complete<>0 AND ($2::numeric IS NULL OR b.source_revision<=$2)
        ORDER BY b.rowid NULLS FIRST"
    ))?;
    Ok(statement
        .query_map(params![id.to_string(), through], blob_row)?
        .collect::<pg::Result<Vec<_>>>()?)
}

pub(super) fn completed_chunk(
    db: &Connection,
    id: CommandId,
    sha256: &str,
    offset: u64,
) -> Result<Option<(ArchiveBlob, Vec<u8>)>> {
    Ok(db
        .query_row(
            &format!(
                "SELECT {BLOB_COLUMNS},c.data AS chunk_bytes FROM archive_blobs b
        JOIN archive_blob_chunks c ON c.command_id=b.command_id AND c.sha256=b.sha256
        WHERE b.command_id=$1 AND b.sha256=$2 AND b.complete<>0 AND c.\"offset\"=$3"
            ),
            params![id.to_string(), sha256, offset],
            |row| Ok((blob_row(row)?, row.get("chunk_bytes")?)),
        )
        .optional()?)
}
