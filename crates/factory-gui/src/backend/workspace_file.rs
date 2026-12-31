use base64::Engine;
use factory_core::CommandId;
use factory_protocol::{
    client::FactoryClient,
    file_preview::{Preview, Request, CHUNK_SIZE},
};
use std::io::Write;

pub(crate) fn filename(target: &str) -> &str {
    target
        .split(['#', '?'])
        .next()
        .unwrap_or_default()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
}

pub(crate) fn media_extension(target: &str) -> Option<&'static str> {
    let (_, ext) = filename(target).rsplit_once('.')?;
    ["glb", "png", "jpg", "jpeg", "gif", "webp"]
        .into_iter()
        .find(|safe| ext.eq_ignore_ascii_case(safe))
}

impl super::Backend {
    pub(crate) fn open_external(&self, source: crate::image_viewer::Source) {
        let sender = self.sender();
        let files = self.external_files.clone();
        self.runtime.spawn(async move {
            let result: anyhow::Result<()> = async {
                let name = match &source {
                    crate::image_viewer::Source::Workspace { target, .. } => target,
                    crate::image_viewer::Source::Attachment(image) => &image.name,
                };
                // Never pass a link, arbitrary extension or Runner path to the OS.
                let ext = media_extension(name)
                    .ok_or_else(|| anyhow::anyhow!("{}", crate::tr!("Ungültiger Dateityp")))?;
                let dir = tempfile::Builder::new()
                    .prefix("yoloforge-preview-")
                    .tempdir()?;
                let path = dir.path().join(format!("preview.{ext}"));
                match source {
                    crate::image_viewer::Source::Workspace {
                        client,
                        command,
                        target,
                        ..
                    } => {
                        let client = client
                            .ok_or_else(|| anyhow::anyhow!("{}", crate::tr!("Nicht verbunden")))?;
                        let mut file = std::fs::File::create_new(&path)?;
                        download(&client, command, &target, &mut file, u64::MAX).await?;
                    }
                    crate::image_viewer::Source::Attachment(image) => {
                        std::fs::write(
                            &path,
                            base64::engine::general_purpose::STANDARD.decode(image.data)?,
                        )?;
                    }
                }
                tokio::task::spawn_blocking(move || crate::views::workspace::open_file(&path))
                    .await??;
                // Launchers often exit before the selected application reads the file.
                files.lock().unwrap().push(dir);
                Ok(())
            }
            .await;
            if let Err(error) = result {
                sender.send(super::Event::Saved(Err(crate::tr!(
                    "Externes Öffnen fehlgeschlagen: {}",
                    error
                ))));
            }
        });
    }
}

/// One version-checked transport for previews and saving the original.
pub(crate) async fn download(
    client: &FactoryClient,
    command: CommandId,
    target: &str,
    output: &mut impl Write,
    limit: u64,
) -> anyhow::Result<()> {
    let mut offset = 0u64;
    let mut version = None;
    let mut expected_bytes = None;
    loop {
        let reply = client
            .file_preview(
                command,
                &Request {
                    target: target.into(),
                    offset: Some(offset),
                    version: version.clone(),
                },
            )
            .await?;
        let Preview::Download {
            data,
            bytes,
            version: received,
        } = reply
        else {
            anyhow::bail!(
                "{}",
                match reply {
                    Preview::RunnerUnavailable =>
                        crate::tr!("Der Runner hat auf die Vorschau nicht geantwortet."),
                    Preview::WorkspaceUnavailable =>
                        crate::tr!("Der Worktree dieser Session ist nicht mehr verfügbar."),
                    Preview::FileUnavailable =>
                        crate::tr!("Die Datei ist im Worktree nicht verfügbar."),
                    _ => crate::tr!("Dateivorschau konnte nicht von der Factory geladen werden."),
                }
            );
        };
        anyhow::ensure!(
            bytes <= limit,
            "{}",
            crate::tr!(
                "Die Datei überschreitet das Vorschau-Budget ({} MiB).",
                limit / (1024 * 1024)
            )
        );
        anyhow::ensure!(
            version.as_ref().is_none_or(|v| v == &received)
                && expected_bytes.is_none_or(|n| n == bytes),
            "File changed during download"
        );
        let chunk = base64::engine::general_purpose::STANDARD.decode(data)?;
        anyhow::ensure!(
            chunk.len() <= CHUNK_SIZE
                && offset + chunk.len() as u64 <= bytes
                && (!chunk.is_empty() || offset == bytes),
            "Invalid file chunk"
        );
        output.write_all(&chunk)?;
        offset += chunk.len() as u64;
        version = Some(received);
        expected_bytes = Some(bytes);
        if offset == bytes {
            return Ok(());
        }
    }
}
