use super::*;

pub(super) fn file_action(
    ctx: &egui::Context,
    app: &mut App,
    command: CommandId,
    target: String,
    action: FileAction,
) {
    match action {
        FileAction::Preview => open_file_preview(ctx, app, command, target),
        FileAction::Save => app.backend.save_workspace_file(command, target),
        FileAction::External => app
            .backend
            .open_external(app.backend.workspace_image_source(command, target)),
    }
}

pub(super) fn preview_link(document: &str, link: &str) -> Option<String> {
    if !factory_protocol::file_preview::is_local(link) {
        return None;
    }
    if link.starts_with(['/', '\\']) || url::Url::parse(link).is_ok() {
        return Some(link.to_owned());
    }
    let path = document.replace('\\', "/");
    if let Some(base) = url::Url::parse(&path)
        .ok()
        .filter(|url| url.scheme() == "file")
    {
        return Some(base.join(link).ok()?.into());
    }
    let root = url::Url::parse("file:///workspace/").ok()?;
    let drive = path.as_bytes().get(1) == Some(&b':');
    let base = if drive {
        root.join(&format!("/{path}"))
    } else {
        root.join(&path)
    }
    .ok()?;
    let resolved = base.join(link).ok()?;
    let prefix = if path.starts_with('/') {
        "file://"
    } else if drive {
        "file:///"
    } else {
        root.as_str()
    };
    resolved.as_str().strip_prefix(prefix).map(str::to_owned)
}

pub(super) fn open_file_preview(
    ctx: &egui::Context,
    app: &mut App,
    command: CommandId,
    target: String,
) {
    ctx.data_mut(|d| d.remove::<crate::glb_preview::Handle>(crate::glb_preview::id()));
    if let Some(name) = crate::image_viewer::workspace_image_name(&target) {
        ctx.data_mut(|d| d.remove::<FilePreviewDialog>(egui::Id::new("opencode-file-preview")));
        app.image_preview = Some(crate::dialogs::ImagePreview::workspace(
            name, command, target, app,
        ));
        return;
    }
    let result = FilePreviewResult::default();
    if crate::glb_preview::is_glb(&target) {
        let handle = app
            .backend
            .glb_preview(ctx.clone(), command, target.clone());
        ctx.data_mut(|d| d.insert_temp(crate::glb_preview::id(), handle));
    } else {
        app.backend
            .file_preview(ctx.clone(), command, target.clone(), result.clone());
    }
    let dialog = FilePreviewDialog {
        target,
        command,
        request: RequestId::new(),
        generation: app.backend.generation,
        result,
    };
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("opencode-file-preview"), dialog));
}

pub(crate) fn show_file_preview(ctx: &egui::Context, app: &mut App) {
    use factory_protocol::file_preview::Preview;
    let id = egui::Id::new("opencode-file-preview");
    let Some(dialog) = ctx.data(|d| d.get_temp::<FilePreviewDialog>(id)) else {
        return;
    };
    if dialog.generation != app.backend.generation {
        ctx.data_mut(|d| d.remove::<crate::glb_preview::Handle>(crate::glb_preview::id()));
        ctx.data_mut(|d| d.remove::<FilePreviewDialog>(id));
        return;
    }
    let model = ctx.data(|d| d.get_temp::<crate::glb_preview::Handle>(crate::glb_preview::id()));
    if model.is_none() {
        let image = match dialog.result.lock().unwrap().as_ref() {
            Some(Ok(Preview::Image { name, .. })) => Some(name.clone()),
            _ => None,
        };
        if let Some(name) = image {
            // Workspace images use the same original-detail viewer as prompt
            // and archive attachments, matching Android's file-preview flow.
            ctx.data_mut(|d| d.remove::<FilePreviewDialog>(id));
            app.image_preview = Some(crate::dialogs::ImagePreview::workspace(
                name,
                dialog.command,
                dialog.target.clone(),
                app,
            ));
            ctx.request_repaint();
            return;
        }
    }
    let compact = model.is_none()
        && matches!(
            dialog.result.lock().unwrap().as_ref(),
            Some(Ok(Preview::File { .. }
                | Preview::NotText
                | Preview::TooLarge))
        );
    let actions = model.is_some()
        || matches!(
            dialog.result.lock().unwrap().as_ref(),
            Some(Ok(Preview::Text { .. }
                | Preview::Image { .. }
                | Preview::File { .. }
                | Preview::TooLarge
                | Preview::NotText))
        );
    let mut size = design::wide_dialog_content_size(ctx.content_rect().size());
    if compact {
        size.x = size.x.min(440.0);
    }
    let mut clicked = None;
    let modal = egui::Modal::new(id)
        .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
        .show(ctx, |ui| {
            ui.set_width(size.x);
            ui.set_max_height(size.y);
            let close = design::dialog_header(ui, crate::tr!("Dateivorschau")).clicked();
            ui.separator();
            let separator_space = 6.0;
            let footer_height = design::SETTINGS_FOOTER_HEIGHT
                + separator_space
                + 2.0 * ui.spacing().item_spacing.y;
            let body_height =
                (ui.available_height() - if actions { footer_height } else { 0.0 }).max(0.0);
            egui::ScrollArea::vertical()
                .id_salt(dialog.request)
                .max_height(body_height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    transcript_style(ui);
                    read_text(ui, &dialog.target, true);
                    let gap = line_height(ui);
                    ui.add_space(gap);
                    if let Some(handle) = &model {
                        handle.show(ui, egui::vec2(size.x, (body_height - 145.0).max(80.0)));
                        return;
                    }
                    let result = dialog.result.lock().unwrap();
                    let error = match result.as_ref() {
                        None => {
                            crate::skeleton::show(ui, crate::skeleton::Kind::History);
                            return;
                        }
                        Some(Ok(Preview::Text { content })) if !content.is_empty() => {
                            let path = dialog.target.split(['#', '?']).next().unwrap_or_default();
                            if matches!(
                                path.rsplit_once('.')
                                    .map(|(_, ext)| ext.to_ascii_lowercase())
                                    .as_deref(),
                                Some("md" | "markdown" | "mdown" | "mkd" | "mkdn")
                            ) {
                                markdown_rendering::render_with_limit(
                                    ui,
                                    &mut app.markdown_cache,
                                    content,
                                    true,
                                    factory_protocol::file_preview::LIMIT,
                                    &mut |link, action| {
                                        clicked = preview_link(&dialog.target, link)
                                            .map(|target| (target, action));
                                    },
                                );
                            } else {
                                read_text(ui, content, true);
                            }
                            return;
                        }
                        Some(Ok(Preview::Text { .. })) => crate::tr!("Die Datei ist leer."),
                        Some(Ok(Preview::Image { .. })) => {
                            // The background read completed during this frame.
                            // Route it through the shared viewer on the next pass.
                            ctx.request_repaint();
                            return;
                        }
                        Some(Ok(Preview::File { .. } | Preview::TooLarge | Preview::NotText)) => {
                            return
                        }
                        Some(Ok(Preview::Download { .. })) => return,
                        Some(Ok(Preview::RunnerUnavailable)) => {
                            crate::tr!("Der Runner hat auf die Vorschau nicht geantwortet.")
                        }
                        Some(Ok(Preview::WorkspaceUnavailable)) => {
                            crate::tr!("Der Worktree dieser Session ist nicht mehr verfügbar.")
                        }
                        Some(Ok(Preview::FileUnavailable)) => {
                            crate::tr!("Die Datei ist im Worktree nicht verfügbar.")
                        }
                        Some(Err(())) => {
                            crate::tr!("Dateivorschau konnte nicht von der Factory geladen werden.")
                        }
                    };
                    read_text(ui, error, true);
                });
            if actions {
                ui.add(egui::Separator::default().spacing(separator_space));
                design::dialog_footer(ui, |ui| {
                    if model.is_some() && ui.button(crate::tr!("Extern öffnen")).clicked() {
                        app.backend.open_external(
                            app.backend
                                .workspace_image_source(dialog.command, dialog.target.clone()),
                        );
                    }
                    let save = if model.is_some() {
                        ui.link(crate::tr!("Originaldatei herunterladen …"))
                    } else {
                        ui.button(crate::tr!("Speichern …"))
                    };
                    #[cfg(test)]
                    ctx.data_mut(|d| {
                        d.insert_temp(egui::Id::new("test-file-preview-save"), save.rect)
                    });
                    if save.clicked() {
                        app.backend
                            .save_workspace_file(dialog.command, dialog.target.clone());
                    }
                });
            }
            close
        });
    #[cfg(test)]
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::new("test-file-preview-bounds"),
            modal.response.rect,
        )
    });
    if modal.inner || modal.should_close() {
        ctx.data_mut(|d| d.remove::<crate::glb_preview::Handle>(crate::glb_preview::id()));
        ctx.data_mut(|d| d.remove::<FilePreviewDialog>(id));
    } else if let Some((target, action)) = clicked {
        file_action(ctx, app, dialog.command, target, action);
    }
}

impl std::hash::Hash for AttachmentSource<'_> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::hash::Hash::hash(&Arc::as_ptr(self.0), state);
    }
}

impl egui::cache::ComputerMut<AttachmentSource<'_>, Arc<PreparedArchiveAttachments>>
    for AttachmentComputer
{
    fn compute(&mut self, source: AttachmentSource<'_>) -> Arc<PreparedArchiveAttachments> {
        let entry = source.0;
        let mut files = archive_inline_files(&entry.message);
        if let Some(value) = entry.message.get(ARCHIVE_FILES_KEY) {
            if let Ok(captured) = serde_json::from_value::<Vec<ArchiveFile>>(value.clone()) {
                files.extend(captured);
            }
        }
        let images = files
            .iter()
            .map(|file| {
                (file.status == "captured" && file.mime.starts_with("image/"))
                    .then(|| {
                        file.data.as_ref().map(|data| PromptImage {
                            name: file.name.clone(),
                            mime: file.mime.clone(),
                            data: data.clone(),
                        })
                    })
                    .flatten()
            })
            .collect();
        Arc::new(PreparedArchiveAttachments {
            _source: entry.clone(),
            files,
            images,
        })
    }
}

pub(super) fn prepared_archive_attachments(
    ctx: &egui::Context,
    entry: &Arc<ArchivedMessage>,
) -> Arc<PreparedArchiveAttachments> {
    // egui evicts entries no longer used by visible/overscan rows. No payload
    // hashing is needed on cache hits, and revisions get new immutable sources.
    ctx.memory_mut(|memory| {
        memory
            .caches
            .cache::<AttachmentCache>()
            .get(AttachmentSource(entry))
    })
}

pub(super) fn attachments(
    ui: &mut egui::Ui,
    app: &mut App,
    command: CommandId,
    entry: &Arc<ArchivedMessage>,
    preview: bool,
    inset: i8,
) {
    let prepared = prepared_archive_attachments(ui.ctx(), entry);
    for (index, file) in prepared.files.iter().enumerate() {
        ui.push_id(("attachment", index), |ui| log_line(ui, inset, |ui| {
            if file.status == "captured" {
                if let Some(data) = &file.data {
                    if let Some(image) = prepared.images[index].as_ref().filter(|_| !preview) {
                        transcript_thumbnail(ui, app, format!("archive/{command}/{}/{index}", entry.sequence), image);
                        return;
                    }
                    if ui.link(crate::tr!("{} speichern …", file.name)).clicked() {
                        match file.bytes() {
                            Ok(Some(_)) => {
                                app.backend.save_input_file(file.name.clone(), data.clone())
                            }
                            _ => app.notice_error(
                                crate::tr!("Anhang nicht verfügbar oder Integritätsprüfung fehlgeschlagen."),
                            ),
                        }
                    }
                }
            } else {
                ui.colored_label(
                    AMBER,
                    crate::tr!("{} · nicht verfügbar ({})", file.name, file.status),
                );
            }
        }));
    }
}

pub(super) fn transcript_thumbnail(
    ui: &mut egui::Ui,
    app: &mut App,
    key: String,
    image: &PromptImage,
) -> egui::Response {
    let bounds = egui::vec2(ui.available_width().clamp(1.0, 240.0), 180.0);
    let size = app.transcript_image_size(&key, image, bounds);
    app.image_thumbnail(ui, key, image, size)
        .on_hover_text(&image.name)
}
