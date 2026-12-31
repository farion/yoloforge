use crate::{journal::Record, Args};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_protocol::{
    client::FactoryClient,
    subagents::{SubagentAssetChunk, SubagentFileRef},
};
use std::{
    io::{Read, Seek, SeekFrom},
    path::Path,
};

pub(crate) async fn capture(
    factory: &FactoryClient,
    record: &Record,
    args: &Args,
    registration: RegistrationId,
    session_id: &str,
    reference: SubagentFileRef,
) -> Result<()> {
    let execution = record
        .agent
        .as_ref()
        .context("Subagent workspace unavailable")?;
    let (spool, file) = tokio::task::block_in_place(|| -> Result<_> {
        let mut roots = Vec::new();
        for root in &args.archive_source_root {
            roots.push(root.canonicalize()?);
        }
        if let Ok(workspace) = Path::new(&execution.workspace.path).canonicalize() {
            roots.push(workspace);
        }
        let spool = tempfile::tempdir()?;
        let (sha256, bytes, path) =
            crate::archive_blobs::spool(&reference.uri, &roots, spool.path(), ARCHIVE_BLOB_LIMIT)?;
        Ok((
            (spool, path),
            ArchiveBlob {
                sha256,
                bytes,
                uri: reference.uri,
                name: reference.name,
                mime: reference.mime,
                message_id: reference.message_id,
                source_revision: 1,
                captured_unix_ms: 0,
            },
        ))
    })?;
    upload_spooled(
        factory,
        record,
        registration,
        session_id,
        &crate::archive_blobs::Pending {
            file,
            offset: 0,
            path: spool.1.clone(),
        },
    )
    .await
}

pub(crate) async fn upload_spooled(
    factory: &FactoryClient,
    record: &Record,
    registration: RegistrationId,
    session_id: &str,
    pending: &crate::archive_blobs::Pending,
) -> Result<()> {
    let file = &pending.file;
    let mut offset = 0;
    while offset < file.bytes {
        let bytes = tokio::task::block_in_place(|| -> Result<_> {
            let mut input = std::fs::File::open(&pending.path)?;
            input.seek(SeekFrom::Start(offset))?;
            let mut bytes = vec![0; ((file.bytes - offset) as usize).min(ARCHIVE_CHUNK_LIMIT)];
            input.read_exact(&mut bytes)?;
            Ok(bytes)
        })?;
        let progress = factory
            .report_subagent_asset(
                &record.command,
                registration,
                &SubagentAssetChunk {
                    ownership_epoch: record.command.ownership_epoch,
                    session_id: session_id.into(),
                    chunk: ArchiveBlobChunk::new(file.clone(), offset, &bytes),
                },
            )
            .await?;
        ensure!(
            progress.next_offset > offset
                && progress.next_offset <= file.bytes
                && progress.complete == (progress.next_offset == file.bytes),
            "Invalid subagent attachment receipt"
        );
        offset = progress.next_offset;
    }
    Ok(())
}
