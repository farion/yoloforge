use super::*;
use std::time::Instant;

impl Backend {
    pub fn pick_attachments(&self, target: RequestId) {
        let s = self.sender();
        self.runtime.spawn_blocking(move || {
            if let Some(paths) = rfd::FileDialog::new()
                .set_title(crate::tr!("Bilder und Dateien anhängen"))
                .pick_files()
            {
                for path in paths {
                    let import = RequestId::new();
                    let name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into();
                    s.send(Event::AttachmentPreparing(target, import, name));
                    s.send(Event::AttachmentPrepared(
                        target,
                        import,
                        load_attachment(&path),
                    ));
                }
            }
        });
    }

    pub fn pick_question_images(&self, server: String, question: QuestionId) {
        let sender = self.sender();
        self.runtime.spawn_blocking(move || {
            if let Some(paths) = rfd::FileDialog::new()
                .set_title(crate::tr!("Bilder hinzufügen"))
                .add_filter(
                    "PNG, JPEG, GIF, WebP",
                    &["png", "jpg", "jpeg", "gif", "webp"],
                )
                .pick_files()
            {
                for path in paths {
                    let image = load_attachment(&path).and_then(|attachment| match attachment {
                        InputAttachment::Image(image) => Ok(image),
                        InputAttachment::ClipboardImage { jpeg, .. } => Ok(jpeg),
                        InputAttachment::File(_) => {
                            Err("PNG, JPEG, GIF oder WebP erforderlich".into())
                        }
                    });
                    sender.send(Event::QuestionImage(server.clone(), question, image));
                }
            }
        });
    }

    pub fn load_attachments(&self, target: RequestId, paths: Vec<PathBuf>) {
        self.load_native_attachments(String::new(), AttachmentTarget::Prompt(target), paths);
    }

    pub(crate) fn load_native_attachments(
        &self,
        server: String,
        target: AttachmentTarget,
        paths: Vec<PathBuf>,
    ) {
        let s = self.sender();
        let paths: Vec<_> = paths
            .into_iter()
            .map(|path| {
                let import = RequestId::new();
                if let Some(event) = target.preparing(
                    import,
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into(),
                ) {
                    s.send(event);
                }
                (import, path)
            })
            .collect();
        self.runtime.spawn_blocking(move || {
            for (import, path) in paths {
                s.send(target.prepared(server.clone(), import, load_attachment(&path)));
            }
        });
    }

    pub(crate) fn attach_clipboard_image(
        &self,
        server: String,
        target: AttachmentTarget,
        name: &'static str,
        bytes: Vec<u8>,
    ) {
        let s = self.sender();
        let import = RequestId::new();
        if let Some(event) = target.preparing(import, name.into()) {
            s.send(event);
        }
        self.runtime.spawn_blocking(move || {
            s.send(target.prepared(server, import, clipboard_attachment(name, &bytes)));
        });
    }

    pub(crate) fn save_log(
        &self,
        rows: Vec<crate::log_view::Row>,
        anonymized: bool,
        source_name: impl Fn(crate::views::LogSource) -> String + Send + 'static,
    ) {
        let sender = self.sender();
        self.runtime.spawn_blocking(move || {
            let name = if anonymized {
                "yoloforge-log-anonymized.txt"
            } else {
                "yoloforge-log.txt"
            };
            if let Some(path) = rfd::FileDialog::new()
                .set_title(crate::tr!("Log exportieren"))
                .set_file_name(name)
                .save_file()
            {
                let text = crate::log_view::export_text(&rows, anonymized, source_name);
                sender.send(Event::Saved(
                    crate::persistence::write_new(&path, text.as_bytes())
                        .map(|()| path.display().to_string())
                        .map_err(|error| {
                            crate::tr!(
                                "Log konnte nicht gespeichert werden: {error}",
                                error = error.to_string()
                            )
                        }),
                ));
            }
        });
    }

    pub fn save_json(&self, name: &str, value: Value) {
        let s = self.sender();
        let name = name.to_string();
        self.runtime.spawn_blocking(move || {
            if let Some(path) = rfd::FileDialog::new().set_file_name(name).save_file() {
                s.send(Event::Saved(
                    crate::persistence::write_new(
                        &path,
                        &serde_json::to_vec_pretty(&value).unwrap_or_default(),
                    )
                    .map(|()| path.display().to_string())
                    .map_err(|e| e.to_string()),
                ));
            }
        });
    }

    pub fn save_screenshot(&self, path: PathBuf, pixels: std::sync::Arc<egui::ColorImage>) {
        let s = self.sender();
        self.runtime.spawn_blocking(move || {
            let result = (|| -> anyhow::Result<String> {
                let bytes = pixels
                    .pixels
                    .iter()
                    .flat_map(|p| p.to_array())
                    .collect::<Vec<_>>();
                let image =
                    image::RgbaImage::from_raw(pixels.size[0] as u32, pixels.size[1] as u32, bytes)
                        .ok_or_else(|| {
                            anyhow::anyhow!("{}", crate::tr!("Ungültiger Screenshot",))
                        })?;
                let mut data = std::io::Cursor::new(Vec::new());
                image::DynamicImage::ImageRgba8(image)
                    .write_to(&mut data, image::ImageFormat::Png)?;
                crate::persistence::write_new(&path, &data.into_inner())?;
                Ok(path.display().to_string())
            })();
            s.send(Event::Saved(result.map_err(|e| e.to_string())));
        });
    }

    pub fn preview(
        &self,
        key: String,
        image: PromptImage,
        max_texture_side: usize,
        resolution: (u32, u32),
    ) {
        let s = self.sender();
        self.runtime.spawn_blocking(move || {
            let started = Instant::now();
            let bytes = crate::persistence::image_bytes(&image);
            let result = decode_thumbnail(bytes, max_texture_side, resolution);
            s.send(Event::Preview(
                key,
                result.map_err(|e| e.to_string()),
                started.elapsed(),
            ));
        });
    }

    pub fn save_archive_file(&self, command: CommandId, hash: String, name: String) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let s = self.sender();
        self.spawn_connected(async move {
            let result = crate::persistence::download_file(&client, command, &hash, &name).await;
            s.send(Event::Saved(result.map_err(|e| e.to_string())));
        });
    }

    pub fn save_subagent_file(&self, root: CommandId, file: ArchiveBlob) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let s = self.sender();
        self.spawn_connected(async move {
            let result =
                crate::persistence::download_archive_bytes(&client, root, &file, &file.name, true)
                    .await;
            s.send(Event::Saved(result.map_err(|e| e.to_string())));
        });
    }

    pub fn export_archive(&self, commands: Vec<CommandId>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let s = self.sender();
        self.spawn_connected(async move {
            let result = async {
                use std::io::Write;
                let path = tokio::task::spawn_blocking(|| rfd::FileDialog::new().set_file_name("opencode-archiv.jsonl").save_file()).await?;
                let Some(path) = path else { return Ok::<_, anyhow::Error>(crate::tr!("Export abgebrochen").to_string()); };
                anyhow::ensure!(!path.exists(), crate::tr!("Zieldatei existiert bereits"));
                let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(std::path::Path::new(".")))?;
                for command in commands {
                    let mut page = client.archive(command, 0, None).await?;
                    let revision = page.status.as_ref().map_or(0, |s| s.revision);
                    writeln!(file, "{}", serde_json::json!({"command_id":command,"status":page.status,"termination":page.termination}))?;
                    loop {
                        for entry in &page.entries { writeln!(file, "{}", serde_json::json!({"command_id":command,"entry":entry}))?; }
                        let after = page.next_after;
                        if page.entries.is_empty() { break; }
                        page = client.archive(command, after, Some(revision)).await?;
                        anyhow::ensure!(page.next_after >= after, crate::tr!("Archivcursor rückläufig"));
                    }
                }
                writeln!(file, "{{\"export_complete\":true}}")?;
                file.as_file().sync_all()?; file.persist_noclobber(&path).map_err(|e| e.error)?;
                Ok(path.display().to_string())
            }.await;
            s.send(Event::Saved(result.map_err(|e| e.to_string())));
        });
    }

    pub fn save_input_file(&self, name: String, data: String) {
        let s = self.sender();
        self.runtime.spawn_blocking(move || {
            use base64::Engine;
            let result = (|| -> anyhow::Result<String> {
                anyhow::ensure!(
                    data.len() <= 6 * 1024 * 1024,
                    crate::tr!("Inline-Datei zu groß")
                );
                let bytes = base64::engine::general_purpose::STANDARD.decode(data)?;
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name(
                        std::path::Path::new(&name)
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy(),
                    )
                    .save_file()
                {
                    crate::persistence::write_new(&path, &bytes)?;
                    Ok(path.display().to_string())
                } else {
                    Ok(crate::tr!("Export abgebrochen").into())
                }
            })();
            s.send(Event::Saved(result.map_err(|e| e.to_string())));
        });
    }

    pub fn start_local(&self) {
        // Render/interaction tests must never start user services.
        #[cfg(test)]
        {
            self.context().data_mut(|data| {
                data.insert_temp(egui::Id::new("test-local-factory-started"), true)
            });
            return;
        }
        #[cfg(not(test))]
        {
            let s = self.sender();
            self.runtime.spawn(async move {
                s.send(Event::Local(
                    crate::persistence::start_local(|step| s.send(Event::LocalProgress(step)))
                        .await
                        .map_err(|e| e.to_string()),
                ));
            });
        }
    }

    pub fn local_runners(&self, server: String, action: crate::local_runners::Action) {
        let client = self.client.clone();
        let mut sender = self.sender();
        // Local process operations must finish even if the UI changes connections.
        sender.generation = u64::MAX;
        self.runtime.spawn(async move {
            let report = match action {
                crate::local_runners::Action::Restart { id } => {
                    crate::local_runners::perform_restart(&server, id).await
                }
                action => {
                    let Some(client) = client else {
                        return;
                    };
                    crate::local_runners::perform(&client, &server, action).await
                }
            };
            let pending: Vec<_> = report
                .runners
                .iter()
                .flatten()
                .filter_map(|runner| {
                    runner
                        .startup_endpoint()
                        .map(|(since, endpoint)| (runner.id, since, endpoint))
                })
                .collect();
            sender.send(Event::LocalRunners(report));
            for (id, since, endpoint) in pending {
                let sender = sender.clone();
                tokio::spawn(async move {
                    if let Err(error) = endpoint.await_startup(UNREACHABLE_AFTER).await {
                        sender.send(Event::RunnerStartupError(id, since, format!("{error:#}")));
                    }
                });
            }
        });
    }
}
