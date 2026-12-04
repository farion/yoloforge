//! Typed relational storage for `archive_status` and `archive_blobs`.
use super::*;

fn integer(row: &pg::Row,column: &str) -> pg::Result<u64> {
    row.get::<_,String>(column)?.parse().map_err(|_|pg::Error::Conversion)
}

pub(super) fn status_with_fingerprint(db: &Connection,id: CommandId) -> Result<Option<(String,ArchiveStatus)>> {
    Ok(db.query_row("SELECT fingerprint,session_id,revision::text AS revision,
        captured_ms::text AS captured_ms,final_scan_complete FROM archive_status WHERE command_id=$1",
        [id.to_string()],|row|Ok((row.get(0)?,ArchiveStatus {
            session_id:row.get("session_id")?,revision:integer(row,"revision")?,
            captured_unix_ms:integer(row,"captured_ms")?,final_scan_complete:row.get("final_scan_complete")?,
        }))).optional()?)
}

pub(super) fn status(db: &Connection,id: CommandId) -> Result<Option<ArchiveStatus>> {
    Ok(status_with_fingerprint(db,id)?.map(|(_,value)|value))
}

pub(super) fn save_status(tx: &Transaction<'_>,id: CommandId,fingerprint: &str,value: &ArchiveStatus) -> Result<()> {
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
        sha256:row.get("sha256")?,bytes:row.get("bytes")?,uri:row.get("uri")?,
        name:row.get("name")?,mime:row.get("mime")?,message_id:row.get("message_id")?,
        source_revision:integer(row,"source_revision")?,captured_unix_ms:integer(row,"captured_ms")?,
    })
}

pub(super) fn blob_progress(db: &Connection,id: CommandId,sha256: &str) -> Result<Option<(ArchiveBlob,u64,bool)>> {
    Ok(db.query_row(&format!("SELECT {BLOB_COLUMNS},b.received,b.complete<>0 AS is_complete
        FROM archive_blobs b WHERE b.command_id=$1 AND b.sha256=$2"),
        params![id.to_string(),sha256],|row|Ok((blob_row(row)?,row.get("received")?,row.get("is_complete")?))).optional()?)
}

pub(super) fn insert_blob(tx: &Transaction<'_>,id: CommandId,file: &ArchiveBlob) -> Result<()> {
    tx.execute("INSERT INTO archive_blobs(command_id,sha256,bytes,uri,name,mime,message_id,source_revision,captured_ms)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        params![id.to_string(),file.sha256,file.bytes,file.uri,file.name,file.mime,
            file.message_id,file.source_revision,file.captured_unix_ms])?;
    Ok(())
}

pub(super) fn completed_blobs(db: &Connection,id: CommandId,through: Option<u64>) -> Result<Vec<ArchiveBlob>> {
    let mut statement=db.prepare(&format!("SELECT {BLOB_COLUMNS} FROM archive_blobs b
        WHERE b.command_id=$1 AND b.complete<>0 AND ($2::numeric IS NULL OR b.source_revision<=$2)
        ORDER BY b.rowid NULLS FIRST"))?;
    Ok(statement.query_map(params![id.to_string(),through],blob_row)?.collect::<pg::Result<Vec<_>>>()?)
}

pub(super) fn completed_chunk(db: &Connection,id: CommandId,sha256: &str,offset: u64) -> Result<Option<(ArchiveBlob,Vec<u8>)>> {
    Ok(db.query_row(&format!("SELECT {BLOB_COLUMNS},c.data AS chunk_bytes FROM archive_blobs b
        JOIN archive_blob_chunks c ON c.command_id=b.command_id AND c.sha256=b.sha256
        WHERE b.command_id=$1 AND b.sha256=$2 AND b.complete<>0 AND c.\"offset\"=$3"),
        params![id.to_string(),sha256,offset],|row|Ok((blob_row(row)?,row.get("chunk_bytes")?))).optional()?)
}

fn fields(value: &serde_json::Value,allowed: &[&str]) -> anyhow::Result<()> {
    let object=value.as_object().ok_or_else(||anyhow::anyhow!("Expected archive state object"))?;
    anyhow::ensure!(object.keys().all(|key|allowed.contains(&key.as_str())),"Unmodeled archive state field");
    Ok(())
}

fn legacy_status(raw: &str) -> anyhow::Result<ArchiveStatus> {
    let value:serde_json::Value=serde_json::from_str(raw)?;
    fields(&value,&["session_id","revision","captured_unix_ms","final_scan_complete"])?;
    Ok(serde_json::from_value(value)?)
}

fn legacy_blob(raw: &str) -> anyhow::Result<ArchiveBlob> {
    let value:serde_json::Value=serde_json::from_str(raw)?;
    fields(&value,&["sha256","bytes","uri","name","mime","message_id","source_revision","captured_unix_ms"])?;
    Ok(serde_json::from_value(value)?)
}

pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_archive_state.sql"))?;
    let mut after=0u64;
    loop {
        let mut statement=tx.prepare("SELECT rowid,command_id,fingerprint,data FROM archive_status
            WHERE rowid>$1 ORDER BY rowid LIMIT 64")?;
        let rows=statement.query_map([after],|row|Ok((row.get::<_,u64>(0)?,row.get::<_,String>(1)?,
            row.get::<_,String>(2)?,row.get::<_,String>(3)?)))?.collect::<pg::Result<Vec<_>>>()?;
        if rows.is_empty() {break;}
        for (rowid,id,fingerprint,raw) in rows {
            let value=legacy_status(&raw)?;
            let command_id:CommandId=id.parse().map_err(|_|anyhow::anyhow!("Invalid command_id at archive_status {rowid}"))?;
            save_status(tx,command_id,&fingerprint,&value).map_err(|e|anyhow::anyhow!("{e:?}"))?;
            anyhow::ensure!(status_with_fingerprint(tx,command_id).map_err(|e|anyhow::anyhow!("{e:?}"))?
                ==Some((fingerprint,value)),"ArchiveStatus round-trip mismatch at row {rowid}");
            after=rowid;
        }
    }
    let mut after=0u64;
    loop {
        let mut statement=tx.prepare("SELECT rowid,command_id,sha256,bytes,data FROM archive_blobs
            WHERE rowid>$1 ORDER BY rowid LIMIT 64")?;
        let rows=statement.query_map([after],|row|Ok((row.get::<_,u64>(0)?,row.get::<_,String>(1)?,
            row.get::<_,String>(2)?,row.get::<_,u64>(3)?,row.get::<_,String>(4)?)))?.collect::<pg::Result<Vec<_>>>()?;
        if rows.is_empty() {break;}
        for (rowid,id,sha256,bytes,raw) in rows {
            let file=legacy_blob(&raw)?;
            anyhow::ensure!(file.sha256==sha256 && file.bytes==bytes,"ArchiveBlob mismatch at row {rowid}");
            tx.execute("UPDATE archive_blobs SET uri=$3,name=$4,mime=$5,message_id=$6,source_revision=$7,captured_ms=$8
                WHERE command_id=$1 AND sha256=$2",
                params![id,sha256,file.uri,file.name,file.mime,file.message_id,file.source_revision,file.captured_unix_ms])?;
            let command_id:CommandId=id.parse().map_err(|_|anyhow::anyhow!("Invalid command_id at archive_blobs {rowid}"))?;
            anyhow::ensure!(blob_progress(tx,command_id,&sha256).map_err(|e|anyhow::anyhow!("{e:?}"))?
                .map(|(saved,_,_)|saved)==Some(file),"ArchiveBlob round-trip mismatch at row {rowid}");
            after=rowid;
        }
    }
    tx.execute_batch("ALTER TABLE archive_status DROP COLUMN data,
        ALTER COLUMN session_id SET NOT NULL,ALTER COLUMN revision SET NOT NULL,
        ALTER COLUMN captured_ms SET NOT NULL,ALTER COLUMN final_scan_complete SET NOT NULL;
        ALTER TABLE archive_blobs DROP COLUMN data,
        ALTER COLUMN uri SET NOT NULL,ALTER COLUMN name SET NOT NULL,ALTER COLUMN mime SET NOT NULL,
        ALTER COLUMN message_id SET NOT NULL,ALTER COLUMN source_revision SET NOT NULL,
        ALTER COLUMN captured_ms SET NOT NULL")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stateless_archive_state_decoders_reject_unknown_fields_and_avoid_json_columns() {
        let status=ArchiveStatus {session_id:"session".into(),revision:u64::MAX,captured_unix_ms:u64::MAX,final_scan_complete:true};
        assert_eq!(legacy_status(&serde_json::to_string(&status).unwrap()).unwrap(),status);
        let mut bad=serde_json::to_value(&status).unwrap();
        bad["extra"]=serde_json::json!(1);
        assert!(legacy_status(&bad.to_string()).is_err());

        let blob=ArchiveBlob {sha256:"a".repeat(64),bytes:u64::MAX,uri:"file:///tmp/x".into(),
            name:"x.bin".into(),mime:"application/octet-stream".into(),message_id:"msg".into(),
            source_revision:u64::MAX,captured_unix_ms:u64::MAX};
        assert_eq!(legacy_blob(&serde_json::to_string(&blob).unwrap()).unwrap(),blob);
        let mut bad=serde_json::to_value(&blob).unwrap();
        bad["extra"]=serde_json::json!(1);
        assert!(legacy_blob(&bad.to_string()).is_err());
        assert!(!BLOB_COLUMNS.contains("json"));
    }
}
