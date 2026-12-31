use super::*;

pub(super) fn factory_artwork(local: bool) -> egui::Image<'static> {
    let (uri, bytes, label) = if local {
        (
            "bytes://onboarding-local.png",
            include_bytes!("../../../../assets/onboarding/local-factory.png").as_slice(),
            crate::tr!("Lokale Factory"),
        )
    } else {
        (
            "bytes://onboarding-connect.png",
            include_bytes!("../../../../assets/onboarding/connect-factory.png").as_slice(),
            crate::tr!("Mit laufender Factory verbinden"),
        )
    };
    egui::Image::from_bytes(uri, bytes)
        .show_loading_spinner(false)
        .alt_text(label)
}

pub(super) fn factory_dialog_header(ui: &mut egui::Ui, title: &str, local: bool) -> bool {
    ui.horizontal_top(|ui| {
        let artwork_width = (ui.available_width() * 0.22).clamp(72.0, 128.0);
        let image = ui.add(
            factory_artwork(local)
                .fit_to_exact_size(egui::vec2(artwork_width, artwork_width * 0.56)),
        );
        #[cfg(test)]
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                egui::Id::new("test-factory-dialog-artwork"),
                (local, image.rect),
            )
        });
        let _ = image;
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            if local {
                design::content_header(ui, title, [], None, None, false, false);
                false
            } else {
                design::dialog_header(ui, title).clicked()
            }
        })
        .inner
    })
    .inner
}

pub(super) fn onboarding_tile(ui: &mut egui::Ui, local: bool, max_height: f32) -> egui::Response {
    let (title, description) = if local {
        (
            crate::tr!("Lokale Factory starten"),
            crate::tr!("Auf diesem Rechner starten und automatisch verbinden."),
        )
    } else {
        (
            crate::tr!("Mit laufender Factory verbinden"),
            crate::tr!("Adresse und Zugangstoken einer bestehenden Factory eingeben."),
        )
    };
    let width = ui.available_width();
    let text_width = (width - 32.0).max(1.0);
    let heading = ui.painter().layout(
        title.into(),
        egui::FontId::proportional(18.0),
        ui.visuals().text_color(),
        text_width,
    );
    let detail = ui.painter().layout(
        description.into(),
        egui::FontId::proportional(14.0),
        MUTED,
        text_width,
    );
    let image_height = (width * 0.56).min((max_height - 135.0).max(0.0));
    // Both choices have the same size, including on narrow windows with wrapped titles.
    let height = image_height + 24.0 + 2.0 * 22.0 + 3.0 * 17.0 + 16.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
    ui.painter().rect_filled(
        rect,
        12.0,
        if response.hovered() || response.has_focus() {
            design::HOVER_FILL
        } else {
            ui.visuals().extreme_bg_color
        },
    );
    factory_artwork(local).paint_at(
        ui,
        egui::Rect::from_min_size(
            rect.min + egui::vec2(12.0, 12.0),
            egui::vec2(width - 24.0, image_height),
        ),
    );
    let text_origin = rect.min + egui::vec2(16.0, image_height + 24.0);
    ui.painter()
        .galley(text_origin, heading, ui.visuals().text_color());
    ui.painter()
        .galley(text_origin + egui::vec2(0.0, 52.0), detail, MUTED);
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            egui::Id::new(if local {
                "test-onboarding-local"
            } else {
                "test-onboarding-connect"
            }),
            rect,
        )
    });
    response
}

impl RunnerEditor {
    pub(crate) fn open(app: &mut App, id: RunnerId, name: String, metadata: String) {
        app.dialog = Some(Dialog::RunnerDetails(Box::new(Self::new(
            app, id, name, metadata,
        ))));
    }

    pub(super) fn new(app: &mut App, id: RunnerId, name: String, metadata: String) -> Self {
        let draft = egui::Id::new(("runner-name-draft", &app.server, id));
        let edited = app
            .backend
            .context()
            .data(|data| data.get_temp::<String>(draft));
        let registered = app
            .snapshot
            .as_ref()
            .is_some_and(|s| s.runners.iter().any(|r| r.id == id))
            || crate::project_sync_view::has_runner(app, id);
        let lookup = (app.online
            && registered
            && !crate::infrastructure::runner_management_incompatible(app))
        .then(|| Self::request(app, id, "GET", Value::Null));
        Self {
            id,
            name: edited.unwrap_or_else(|| name.clone()),
            original: name,
            metadata,
            workspace: None,
            issues: Vec::new(),
            draft,
            lookup,
            saving: None,
            registered,
            confirm_remove: false,
        }
    }

    pub(super) fn request(app: &mut App, id: RunnerId, method: &str, body: Value) -> u64 {
        let request = app.next_request;
        app.next_request += 1;
        app.backend.request(
            request,
            method.into(),
            format!("/v1/desktop/runners/{id}"),
            body,
        );
        request
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        height: f32,
        modal: egui::Id,
    ) -> bool {
        if let Some(result) = self.lookup.and_then(|id| app.responses.remove(&id)) {
            self.lookup = None;
            match result.map(|value| serde_json::from_value::<RunnerDetails>(value)) {
                Ok(Ok(details)) => {
                    if self.name == self.original {
                        self.name.clone_from(&details.name);
                    }
                    self.original = details.name;
                    self.workspace = details.workspace_path;
                    self.issues = details.issues;
                }
                failure => {
                    app.action_errors.push((
                        crate::overview::now_ms(),
                        format!("Runner details: {failure:?}"),
                    ));
                    app.notice_error(crate::tr!(
                        "Runner-Pfad konnte nicht geladen werden. Details stehen im Log."
                    ));
                }
            }
        }
        if let Some(result) = self.saving.and_then(|id| app.responses.remove(&id)) {
            self.saving = None;
            match result {
                Ok(_) => {
                    self.original = self.name.trim().to_owned();
                    self.name.clone_from(&self.original);
                    ui.ctx().data_mut(|data| data.remove::<String>(self.draft));
                    app.notice_success(crate::tr!("Runner umbenannt."));
                }
                Err(failure) => {
                    app.action_errors
                        .push((crate::overview::now_ms(), failure.message.clone()));
                    app.notice_error(if failure.message.contains("Runner name already in use") {
                        crate::tr!("Dieser Runner-Name ist bereits vergeben.")
                    } else {
                        crate::tr!(
                            "Runner-Name konnte nicht gespeichert werden. Details stehen im Log."
                        )
                    });
                }
            }
        }
        let admin = app
            .access
            .as_ref()
            .is_some_and(|access| access.role == DeviceRole::Admin);
        let owned = app
            .local_runners
            .iter()
            .find(|r| r.id == self.id && r.visible(&app.server));
        let local_path = owned.and_then(|r| r.root().ok());
        let locally_managed = owned.is_some();
        let unavailable = design::offline(app.online)
            .or(design::incompatible(
                crate::infrastructure::runner_management_incompatible(app),
            ))
            .or((!admin).then_some(crate::tr!("Ein Admin-Zugang ist erforderlich.")))
            .or(design::pending(
                app.local_runners_busy || self.saving.is_some(),
            ));
        let body = egui::ScrollArea::vertical().id_salt((modal, self.confirm_remove))
            .max_height((height - design::SETTINGS_FOOTER_HEIGHT - 12.0).max(0.0))
            .min_scrolled_height(0.0).auto_shrink([false, true]).show(ui, |ui| {
                if self.confirm_remove {
                    ui.label(crate::tr!("„{name}“ aus der Factory entfernen?", name = self.original));
                    ui.label(crate::tr!("Alle laufenden und wartenden Aufträge auf diesem Runner werden abgebrochen. Der Zugang wird widerrufen. Arbeitsdaten bleiben erhalten."));
                    return;
                }
                design::settings_field(ui, crate::tr!("Name"), |ui| {
                    let blocked = unavailable.or((!self.registered).then_some(crate::tr!("Der Runner ist noch nicht verbunden.")));
                    design::action_scope(ui, blocked, |ui| {
                        if ui.add(design::singleline(&mut self.name).desired_width(f32::INFINITY)).changed() {
                            ui.ctx().data_mut(|data| data.insert_temp(self.draft, self.name.clone()));
                        }
                    });
                });
                if let Some(path) = local_path {
                    design::settings_field(ui, crate::tr!("Lokales Runner-Verzeichnis"), |ui| { ui.label(path.display().to_string()); });
                }
                design::settings_field(ui, crate::tr!("Arbeitsverzeichnis"), |ui| {
                    if self.lookup.is_some() { ui.spinner(); }
                    else { ui.label(self.workspace.as_deref().unwrap_or(crate::tr!("Nicht gemeldet"))); }
                });
                let runner = app.header_presence.as_ref().and_then(|presence| presence.runners.iter().find(|r| r.id == self.id))
                    .or_else(|| app.snapshot.as_ref().and_then(|snapshot| snapshot.runners.iter().find(|r| r.id == self.id)));
                if let Some(metadata) = crate::connection_info::runner_dialog_metadata(app, self.id) {
                    ui.label(metadata);
                } else {
                    ui.label(&self.metadata);
                }
                if let Some(error) = runner.and_then(|runner| runner.resources.as_ref())
                    .and_then(|resources| resources.workspace_error.as_deref()) {
                    ui.colored_label(RED, crate::tr!("Arbeitsbereich nicht verfügbar"));
                    ui.add(egui::Label::new(egui::RichText::new(error).color(RED)).wrap());
                }
                let issues = runner.map_or(self.issues.as_slice(), |runner| runner.issues.as_slice());
                let (deliveries, issues): (Vec<_>, Vec<_>) = issues.iter()
                    .partition(|issue| crate::infrastructure::is_result_delivery_issue(issue));
                if !deliveries.is_empty() {
                    ui.colored_label(AMBER, crate::tr!("Ergebnisübertragung ausstehend"));
                    ui.label(crate::infrastructure::result_delivery_notice());
                    egui::CollapsingHeader::new(crate::tr!("Technische Details")).id_salt("result-delivery").show(ui, |ui| {
                        for issue in deliveries {
                            ui.label(format!("{}: {}", issue.operation, issue.message));
                        }
                    });
                }
                let (read_failures, other): (Vec<&RunnerIssue>, Vec<&RunnerIssue>) = issues.into_iter()
                    .partition(|issue| crate::infrastructure::is_opencode_read_transport_issue(issue));
                if !read_failures.is_empty() {
                    ui.colored_label(AMBER, crate::infrastructure::opencode_read_notice());
                    ui.collapsing(crate::tr!("Technische Details"), |ui| {
                        for issue in read_failures {
                            ui.label(format!("{}: {}", issue.operation, issue.message));
                        }
                    });
                }
                let (retries, other): (Vec<_>, Vec<_>) = other.into_iter()
                    .partition(|issue| issue.automatically_retried());
                if !retries.is_empty() {
                    for issue in retries {
                        ui.label(egui::RichText::new(&issue.operation).strong());
                        ui.add(egui::Label::new(egui::RichText::new(&issue.message).color(AMBER)).wrap());
                    }
                }
                if !other.is_empty() {
                    ui.colored_label(RED, crate::tr!("Fehlerhaft"));
                    for issue in other {
                        ui.label(egui::RichText::new(&issue.operation).strong());
                        ui.add(egui::Label::new(egui::RichText::new(&issue.message).color(RED)).wrap());
                    }
                }
                ui.separator();
                ui.label(egui::RichText::new(crate::tr!("Laufende Tätigkeiten")).strong());
                for line in crate::connection_info::runner_work_lines(app, self.id) {
                    ui.add(egui::Label::new(&line).truncate()).on_hover_text(line);
                }
            });
        #[cfg(test)]
        ui.ctx()
            .data_mut(|data| data.insert_temp(modal.with("test-runner-body"), body.inner_rect));
        let _ = body;
        ui.separator();
        let mut close = false;
        design::settings_footer(
            ui,
            ui.cursor().top() + design::SETTINGS_FOOTER_HEIGHT,
            |ui| {
                if self.confirm_remove {
                    if design::button(
                        ui,
                        egui::Button::new(crate::tr!("Runner entfernen")),
                        unavailable,
                    )
                    .clicked()
                    {
                        app.manage_local_runners(crate::local_runners::Action::RemoveRemote(
                            self.id,
                        ));
                        close = true;
                    }
                    if ui.button(crate::tr!("Abbrechen")).clicked() {
                        self.confirm_remove = false;
                    }
                    return;
                }
                let name = self.name.trim();
                let blocked = unavailable
                    .or(design::pending(self.lookup.is_some()))
                    .or((!self.registered)
                        .then_some(crate::tr!("Der Runner ist noch nicht verbunden.")))
                    .or(
                        (name.is_empty() || name.len() > 80 || name.chars().any(char::is_control))
                            .then_some(crate::tr!(
                                "Bitte einen gültigen Runner-Namen eingeben (max. 80 Byte)."
                            )),
                    )
                    .or((name == self.original)
                        .then_some(crate::tr!("Der Name wurde nicht geändert.")));
                let save = design::button(ui, egui::Button::new(crate::tr!("Speichern")), blocked);
                #[cfg(test)]
                ui.ctx()
                    .data_mut(|data| data.insert_temp(modal.with("test-runner-save"), save.rect));
                if save.clicked() {
                    self.saving = Some(Self::request(
                        app,
                        self.id,
                        "PUT",
                        json!(RunnerName { name: name.into() }),
                    ));
                }
                if design::button(
                    ui,
                    egui::Button::new(crate::tr!("Runner entfernen")),
                    unavailable,
                )
                .clicked()
                {
                    if locally_managed {
                        app.dialog = Some(Dialog::RemoveLocalRunner {
                            id: self.id,
                            name: self.original.clone(),
                        });
                        close = true;
                    } else {
                        self.confirm_remove = true;
                    }
                }
            },
        );
        close
    }
}

pub(super) fn show_about(ctx: &egui::Context) -> bool {
    let available = ctx.content_rect().size() - egui::Vec2::splat(2.0 * design::DIALOG_OUTER_GAP);
    let width = available.x.min(available.y * 4.0 / 3.0).clamp(1.0, 840.0);
    let size = egui::vec2(width, width * 3.0 / 4.0);
    let response = egui::Modal::new(egui::Id::new("yoloforge-about"))
        .frame(egui::Frame::window(&ctx.style()).inner_margin(0))
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            egui::Image::from_bytes(
                "bytes://yoloforge-about.jpg",
                include_bytes!("../../../../yoloforge.jpg").as_slice(),
            )
            .show_loading_spinner(false)
            .paint_at(ui, rect);

            let padding = design::DIALOG_PADDING as f32;
            let content = rect.shrink(padding);
            let header_band =
                egui::Rect::from_min_max(rect.min, egui::pos2(rect.right(), content.top() + 36.0));
            let shade = egui::Color32::from_black_alpha(185);
            ui.painter().rect_filled(header_band, 0, shade);
            let mut header =
                ui.new_child(egui::UiBuilder::new().id_salt("header").max_rect(content));
            header.visuals_mut().override_text_color = Some(egui::Color32::WHITE);
            let close = design::dialog_header(&mut header, crate::tr!("About")).clicked();

            let mut footer = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt("info")
                    .max_rect(content)
                    .layout(egui::Layout::bottom_up(egui::Align::Max)),
            );
            footer.visuals_mut().override_text_color = Some(egui::Color32::WHITE);
            footer.visuals_mut().hyperlink_color = egui::Color32::WHITE;
            let backing = footer.painter().add(egui::Shape::Noop);
            let link = footer.hyperlink_to("GitHub", ABOUT_GITHUB);
            let license = footer.label(crate::tr!("License GPL v3.0"));
            let version = footer.label(concat!("v", env!("CARGO_PKG_VERSION")));
            let name = footer.heading("YoloForge");
            let info = link
                .rect
                .union(license.rect)
                .union(version.rect)
                .union(name.rect);
            footer.painter().set(
                backing,
                egui::Shape::rect_filled(info.expand(12.0), 6, shade),
            );
            #[cfg(test)]
            ui.ctx().data_mut(|data| {
                data.insert_temp(egui::Id::new("test-about-layout"), (rect, info, link.rect))
            });
            close
        });
    response.inner || response.should_close()
}
