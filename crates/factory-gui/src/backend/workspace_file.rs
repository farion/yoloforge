use factory_core::CommandId;
use factory_protocol::{client::FactoryClient, file_preview::{Preview, Request, CHUNK_SIZE}};
use base64::Engine;
use std::io::Write;

/// One version-checked transport for previews and saving the original.
pub(crate) async fn download(
    client: &FactoryClient, command: CommandId, target: &str,
    output: &mut impl Write, limit: u64,
) -> anyhow::Result<()> {
    let mut offset = 0u64;
    let mut version = None;
    let mut expected_bytes = None;
    loop {
        let reply = client.file_preview(command, &Request {
            target: target.into(), offset: Some(offset), version: version.clone(),
        }).await?;
        let Preview::Download { data, bytes, version: received } = reply else {
            anyhow::bail!("{}", match reply {
                Preview::RunnerUnavailable => crate::tr!("Der Runner hat auf die Vorschau nicht geantwortet."),
                Preview::WorkspaceUnavailable => crate::tr!("Der Worktree dieser Session ist nicht mehr verfügbar."),
                Preview::FileUnavailable => crate::tr!("Die Datei ist im Worktree nicht verfügbar."),
                _ => crate::tr!("Dateivorschau konnte nicht von der Factory geladen werden."),
            });
        };
        anyhow::ensure!(bytes <= limit, "{}", crate::tr!("Die Datei überschreitet das Vorschau-Budget ({} MiB).", limit / (1024 * 1024)));
        anyhow::ensure!(version.as_ref().is_none_or(|v| v == &received)
            && expected_bytes.is_none_or(|n| n == bytes), "File changed during download");
        let chunk = base64::engine::general_purpose::STANDARD.decode(data)?;
        anyhow::ensure!(chunk.len() <= CHUNK_SIZE && offset + chunk.len() as u64 <= bytes
            && (!chunk.is_empty() || offset == bytes), "Invalid file chunk");
        output.write_all(&chunk)?;
        offset += chunk.len() as u64;
        version = Some(received);
        expected_bytes = Some(bytes);
        if offset == bytes { return Ok(()); }
    }
}
