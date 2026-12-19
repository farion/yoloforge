use crate::{app::App, backend::Failure, design};
use factory_core::ProjectId;
use factory_protocol::settings_values::{valid_key, Catalog, Entry, Grants, Kind, Save};
use serde_json::{json, Value};

type Pending = tokio::sync::oneshot::Receiver<Result<Value, Failure>>;

#[derive(Default)]
pub(crate) struct View {
    catalog: Option<Catalog>,
    pending: Option<(bool, Pending)>,
    error: Option<String>,
    dialog: Option<Dialog>,
    discard: bool,
    interrupted: bool,
}

enum Dialog {
    Edit(Form),
    Delete(String),
}

struct Form {
    old: Option<String>,
    input: Save,
}

impl Form {
    fn new(kind: Kind) -> Self {
        Self {
            old: None,
            input: Save {
                key: String::new(),
                kind,
                description: String::new(),
                grants: Grants::default(),
                value: Some(String::new()),
            },
        }
    }

    fn edit(entry: &Entry) -> Self {
        let key = entry.metadata.input.key.clone();
        Self {
            old: Some(key.clone()),
            input: Save {
                key,
                kind: entry.metadata.input.kind,
                description: entry.metadata.description.clone(),
                grants: entry.grants.clone(),
                value: (entry.metadata.input.kind == Kind::Value)
                    .then(|| entry.value.clone().unwrap_or_default()),
            },
        }
    }

    fn validation_error(&self) -> Option<&'static str> {
        if !valid_key(&self.input.key) {
            Some(crate::tr!("Der Key muss mit A–Z beginnen und darf höchstens 64 Zeichen enthalten: A–Z, 0–9 und _."))
        } else if self.input.description.trim().is_empty() {
            Some(crate::tr!("Beschreibung fehlt."))
        } else if self.input.kind == Kind::Secret
            && self.input.value.as_ref().is_some_and(String::is_empty)
        {
            Some(crate::tr!("Secret fehlt."))
        } else {
            None
        }
    }

    fn title(&self) -> &'static str {
        match (self.input.kind, self.old.is_some()) {
            (Kind::Value, false) => crate::tr!("Wert hinzufügen"),
            (Kind::Value, true) => crate::tr!("Wert bearbeiten"),
            (Kind::Secret, false) => crate::tr!("Secret hinzufügen"),
            (Kind::Secret, true) => crate::tr!("Secret bearbeiten"),
        }
    }

    fn show(&mut self, ui: &mut egui::Ui, catalog: &Catalog, factory: bool) {
        let mut key = |ui: &mut egui::Ui| {
            design::settings_field(ui, crate::tr!("Key"), |ui| {
                ui.add(design::singleline(&mut self.input.key)
                    .hint_text(design::input_hint("DEPLOY_URL"))
                    .desired_width(f32::INFINITY))
            })
        };
        let mut description = |ui: &mut egui::Ui| {
            design::settings_field(ui, crate::tr!("Beschreibung"), |ui| {
                ui.add(design::singleline(&mut self.input.description).desired_width(f32::INFINITY))
            })
        };
        let (key, description) = if ui.available_width() >= 480.0 {
            ui.columns(2, |columns| {
                (key(&mut columns[0]), description(&mut columns[1]))
            })
        } else {
            (key(ui), description(ui))
        };
        let secret = self.input.kind == Kind::Secret;
        if secret && self.old.is_some() {
            let mut replace = self.input.value.is_some();
            if ui
                .checkbox(&mut replace, crate::tr!("Secret ersetzen"))
                .changed()
            {
                self.input.value = replace.then(String::new);
            }
        }
        let value = self.input.value.as_mut().map(|value| {
            design::settings_field(
                ui,
                if secret { "Secret" } else { crate::tr!("Wert") },
                |ui| {
                    let response = ui.add(
                        design::multiline(value)
                            .desired_width(f32::INFINITY)
                            .desired_rows(1)
                            .password(secret),
                    );
                    if secret {
                        // Keep the secret only in the live form, not in egui's undo history.
                        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), response.id) {
                            state.clear_undoer();
                            state.store(ui.ctx(), response.id);
                        }
                    }
                    response
                },
            )
        });
        #[cfg(test)]
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                egui::Id::new("test-values-fields"),
                (key.rect, description.rect, value.as_ref().map(|v| v.rect)),
            )
        });
        let _ = (key, description, value);

        if factory {
            grant_group(
                ui,
                crate::tr!("Projekte"),
                catalog.projects.iter().map(|p| (p.name.as_str(), vec![p.id])),
                &mut self.input.grants.projects,
            );
        }
        grant_group(
            ui,
            crate::tr!("Agenten"),
            agent_choices(&catalog.agents).into_iter(),
            &mut self.input.grants.agents,
        );
        grant_group(
            ui,
            crate::tr!("Workflows"),
            catalog
                .workflows
                .iter()
                .map(|workflow| (workflow.as_str(), vec![workflow.clone()])),
            &mut self.input.grants.workflows,
        );
    }
}

fn agent_name(role: &str) -> &str {
    match role {
        "implementer" => "Implementer",
        "reviewer" => "Reviewer",
        "merger" | "integrator" => "Integrator",
        "direct" => crate::tr!("Chat"),
        "release-agent" => crate::tr!("Projekt-Engineer"),
        "supervisor" => "Supervisor",
        "orchestrator" | "orchestrator-question" => "Orchestrator",
        "memorizer" | "orchestrator-memory" => "Memorizer",
        _ => role,
    }
}

fn agent_choices(roles: &[String]) -> Vec<(&str, Vec<String>)> {
    let mut choices: Vec<(&str, Vec<String>)> = vec![];
    for role in roles {
        let name = agent_name(role);
        if let Some((_, variants)) = choices.iter_mut().find(|(label, _)| *label == name) {
            variants.push(role.clone());
        } else {
            choices.push((name, vec![role.clone()]));
        }
    }
    choices
}

fn base_path(project: Option<ProjectId>) -> String {
    project.map_or_else(
        || "/v1/factory/values".into(),
        |id| format!("/v1/projects/{id}/values"),
    )
}

impl View {
    #[cfg(test)]
    pub(crate) fn test_catalog(project: ProjectId) -> Self {
        Self {
            catalog: Some(Catalog {
                entries: vec![Entry {
                    metadata: factory_protocol::settings_values::Metadata {
                        input: factory_protocol::settings_values::Input {
                            key: "EXISTING".into(),
                            kind: Kind::Value,
                        },
                        description: "Fixture value".into(),
                    },
                    grants: Grants::default(),
                    shadows_factory: false,
                    value: Some("fixture".into()),
                }],
                projects: vec![factory_protocol::settings_values::ProjectChoice {
                    id: project,
                    name: "Fixture Project".into(),
                }],
                agents: [
                    "implementer",
                    "reviewer",
                    "merger",
                    "integrator",
                    "direct",
                    "memorizer",
                ]
                .map(str::to_owned)
                .to_vec(),
                workflows: ["implementation", "release"].map(str::to_owned).to_vec(),
            }),
            ..Self::default()
        }
    }

    pub(crate) fn dialog_open(&self) -> bool {
        self.dialog.is_some()
    }

    fn request(&mut self, app: &App, method: &'static str, path: String, body: Value) {
        self.pending = app
            .backend
            .values_request(method, path, body)
            .map(|p| (method == "GET", p));
        self.error = self
            .pending
            .is_none()
            .then(|| crate::tr!("Keine Verbindung zur Factory.").into());
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        project: Option<ProjectId>,
        bottom: f32,
    ) {
        let base = base_path(project);
        if self.catalog.is_none() && self.pending.is_none() && self.error.is_none() {
            self.request(app, "GET", base.clone(), Value::Null);
        }
        if let Some((is_read, request)) = &mut self.pending {
            let read = *is_read;
            let result = match request.try_recv() {
                Ok(result) => Some(result),
                Err(tokio::sync::oneshot::error::TryRecvError::Empty) => None,
                Err(tokio::sync::oneshot::error::TryRecvError::Closed) => Some(Err(Failure {
                    message: crate::tr!("Keine Verbindung zur Factory.").into(),
                    uncertain: true,
                })),
            };
            if let Some(result) = result {
                self.pending = None;
                match result {
                    Ok(value) if read => match serde_json::from_value(value) {
                        Ok(data) => self.catalog = Some(data),
                        Err(_) => {
                            self.error = Some(
                                crate::tr!("Werte und Secrets konnten nicht geladen werden.")
                                    .into(),
                            )
                        }
                    },
                    Ok(_) => {
                        self.dialog = None;
                        self.request(app, "GET", base.clone(), Value::Null);
                    }
                    Err(error) => {
                        self.interrupted = !read && error.uncertain;
                        self.error = Some(if self.interrupted {
                            crate::tr!("Verbindung beim Speichern unterbrochen. Liste neu laden und Eintrag prüfen.").into()
                        } else {
                            error.message
                        })
                    }
                }
            }
        }
        if !self.dialog_open() {
            if self.pending.is_some() {
                if self.catalog.is_none() {
                    crate::skeleton::show(ui, crate::skeleton::Kind::Form);
                } else {
                    ui.spinner();
                }
                return;
            }
            if let Some(error) = &self.error {
                ui.colored_label(crate::app::RED, error);
                if ui.button(crate::tr!("Neu laden")).clicked() {
                    self.request(app, "GET", base, Value::Null);
                }
                return;
            }
        }
        let Some(catalog) = &self.catalog else {
            return;
        };
        let open = self.dialog_open();
        ui.add_enabled_ui(!open, |ui| {
            egui::ScrollArea::vertical()
                .id_salt((project, "values-list"))
                .max_height((bottom - ui.cursor().top()).max(0.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (kind, title) in [
                        (Kind::Value, crate::tr!("Werte")),
                        (Kind::Secret, "Secrets"),
                    ] {
                        values_section_header(ui, title, |ui| {
                            let add = design::icon_button(ui, egui_phosphor::regular::PLUS, crate::tr!("Hinzufügen"), None);
                            #[cfg(test)]
                            if kind == Kind::Value {
                                ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-values-add"), add.rect));
                            }
                            if add.clicked() {
                                self.dialog = Some(Dialog::Edit(Form::new(kind)));
                            }
                        });
                        values_row(ui, [crate::tr!("Key"), crate::tr!("Wert"), crate::tr!("Beschreibung")], true, false, false, |_| {});
                        for (index, entry) in catalog.entries.iter()
                            .filter(|e| e.metadata.input.kind == kind).enumerate()
                        {
                            let value = if kind == Kind::Secret { crate::tr!("Gespeichert (verdeckt)") }
                                else { entry.value.as_deref().unwrap_or_default() };
                            ui.push_id((title, &entry.metadata.input.key), |ui| {
                                values_row(ui, [&entry.metadata.input.key, value, &entry.metadata.description],
                                    false, index % 2 == 0, entry.shadows_factory, |ui| {
                                    let edit = design::icon_button(ui, egui_phosphor::regular::PENCIL_SIMPLE, crate::tr!("Bearbeiten"), None);
                                    let delete = design::icon_button(ui, egui_phosphor::regular::TRASH, crate::tr!("Löschen"), None);
                                    #[cfg(test)]
                                    ui.ctx().data_mut(|data| {
                                        data.insert_temp(egui::Id::new("test-values-edit"), edit.rect);
                                        data.insert_temp(egui::Id::new("test-values-delete"), delete.rect);
                                    });
                                    if edit.clicked() {
                                        self.dialog = Some(Dialog::Edit(Form::edit(entry)));
                                    }
                                    if delete.clicked() {
                                        self.dialog = Some(Dialog::Delete(entry.metadata.input.key.clone()));
                                    }
                                });
                            });
                        }
                        ui.separator();
                    }
                });
        });
    }

    pub(crate) fn overlay(
        &mut self,
        ctx: &egui::Context,
        app: &App,
        project: Option<ProjectId>,
    ) {
        let (Some(dialog), Some(catalog)) = (&mut self.dialog, &self.catalog) else { return };
        let saving = design::saving(self.pending.is_some());
        let blocked = saving.or(design::offline(app.online)).or(self.interrupted
            .then_some(crate::tr!("Liste neu laden")));
        let size = design::dialog_content_size(ctx.content_rect().size());
        let frame = egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING);
        let id = egui::Id::new((project, "values-dialog", self.discard));
        let viewport = ctx.content_rect().shrink(design::DIALOG_OUTER_GAP);
        let modal = egui::Modal::new(id).frame(frame)
            .area(egui::Modal::default_area(id).constrain_to(viewport).default_size(viewport.size()));
        if self.discard {
            let response = modal.show(ctx, |ui| {
                ui.set_width(size.x.min(440.0));
                let back = design::dialog_header(ui, crate::tr!("Änderungen verwerfen?")).clicked();
                ui.separator();
                design::dialog_footer(ui, |ui| {
                    let discard = ui.button(crate::tr!("Verwerfen")).clicked();
                    let stay = ui.button(crate::tr!("Weiter bearbeiten")).clicked();
                    (discard, stay || back)
                })
            });
            if response.inner.0 {
                self.dismiss(app, project);
            } else if response.inner.1 || response.should_close() {
                self.discard = false;
            }
            return;
        }
        let response = modal.show(ctx, |ui| {
            let (title, width) = match dialog {
                Dialog::Edit(form) => (form.title(), 620.0),
                Dialog::Delete(_) => (crate::tr!("Eintrag wirklich löschen?"), 440.0),
            };
            ui.set_width(size.x.min(width));
            ui.set_max_height(size.y);
            // Leave room for the divider and widget spacing around the compact footer.
            let bottom = ui.cursor().top() + size.y - 24.0;
            let close = design::dialog_header(ui, title).clicked();
            ui.separator();
            let validation = match dialog {
                Dialog::Edit(form) => form.validation_error(),
                Dialog::Delete(_) => None,
            };
            let _body = egui::ScrollArea::vertical()
                .id_salt((project, "values-dialog-body"))
                .max_height(design::settings_body_height(ui, bottom))
                .min_scrolled_height(0.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if let Some(message) = self.error.as_deref().or(validation) {
                        ui.colored_label(crate::app::RED, message);
                    }
                    ui.add_enabled_ui(saving.is_none(), |ui| match dialog {
                        Dialog::Edit(form) => form.show(ui, catalog, project.is_none()),
                        Dialog::Delete(key) => { ui.label(egui::RichText::new(key.as_str()).monospace()); }
                    });
                });
            #[cfg(test)]
            ctx.data_mut(|data| data.insert_temp(egui::Id::new("test-values-scroll"),
                (_body.inner_rect, _body.content_size)));
            ui.separator();
            design::dialog_footer(ui, |ui| {
                let base = base_path(project);
                let request = match dialog {
                    Dialog::Delete(key) => design::button(ui, egui::Button::new(crate::tr!("Löschen")), blocked)
                        .clicked().then(|| ("DELETE", format!("{base}/{key}"), Value::Null)),
                    Dialog::Edit(form) => design::settings_save_button(ui, blocked.or(form.validation_error()))
                        .clicked().then(|| {
                            let (method, path) = match &form.old {
                                Some(key) => ("PUT", format!("{base}/{key}")),
                                None => ("POST", base),
                            };
                            (method, path, json!(&form.input))
                        }),
                };
                let cancel_label = if self.interrupted { crate::tr!("Liste neu laden") } else { crate::tr!("Abbrechen") };
                let cancel = design::button(ui, egui::Button::new(cancel_label), saving);
                #[cfg(test)]
                ctx.data_mut(|data| data.insert_temp(egui::Id::new("test-values-cancel"), cancel.rect));
                if saving.is_some() {
                    ui.spinner();
                }
                (request, cancel.clicked(), close && saving.is_none())
            })
        });
        if response.response.rect.bottom() > viewport.bottom() + 1.0 {
            ctx.request_discard("Values dialog grew past its viewport margin");
        }
        #[cfg(test)]
        ctx.data_mut(|data| data.insert_temp(egui::Id::new("test-values-dialog"), response.response.rect));
        let (request, cancel, close) = response.inner;
        if let Some((method, path, body)) = request {
            self.request(app, method, path, body);
        } else if cancel || (close && matches!(dialog, Dialog::Delete(_))) {
            self.dismiss(app, project);
        } else if close {
            self.discard = true;
        }
    }

    fn dismiss(&mut self, app: &App, project: Option<ProjectId>) {
        self.dialog = None;
        self.discard = false;
        self.error = None;
        if std::mem::take(&mut self.interrupted) {
            self.request(app, "GET", base_path(project), Value::Null);
        }
    }
}

/// Shared full-width geometry for Factory and project values, including the header.
const VALUES_TABLE_PADDING: f32 = 8.0;

fn values_section_header(
    ui: &mut egui::Ui,
    title: &str,
    action: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        design::section_heading(ui, title);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(VALUES_TABLE_PADDING);
            action(ui);
        });
    });
}

fn values_row(
    ui: &mut egui::Ui,
    cells: [&str; 3],
    heading: bool,
    striped: bool,
    shadows_factory: bool,
    actions: impl FnOnce(&mut egui::Ui),
) {
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), design::LIST_ROW_HEIGHT), egui::Sense::hover(),
    );
    if heading || striped {
        ui.painter().rect_filled(rect, 0.0, if heading {
            design::SEPARATOR_COLOR
        } else {
            ui.visuals().faint_bg_color
        });
    }
    let padding = VALUES_TABLE_PADDING;
    let action_width = 2.0 * design::ICON_BUTTON_SIZE + ui.spacing().item_spacing.x;
    let text_width = (rect.width() - action_width - 5.0 * padding).max(0.0);
    let widths = [text_width * 0.30, text_width * 0.27, text_width * 0.43];
    let mut left = rect.left() + padding;
    for (index, (text, width)) in cells.into_iter().zip(widths).enumerate() {
        let cell = egui::Rect::from_min_size(egui::pos2(left, rect.top()), egui::vec2(width, rect.height()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(cell).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            let display = text.replace(['\r', '\n'], " ");
            let mut rich = egui::RichText::new(display);
            if heading { rich = rich.strong(); }
            else if index == 0 { rich = rich.monospace(); }
            let response = ui.add(egui::Label::new(rich).truncate().halign(egui::Align::LEFT));
            if index == 0 && shadows_factory {
                design::InfoTooltip::new(text, "")
                    .section(crate::tr!("Gültigkeit"), crate::tr!("Überschreibt Factory-Eintrag")).show(response);
            } else { response.on_hover_text(text); }
        });
        left += width + padding;
    }
    let actions_rect = egui::Rect::from_min_max(egui::pos2(left, rect.top()), rect.right_bottom() - egui::vec2(padding, 0.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(actions_rect).layout(egui::Layout::left_to_right(egui::Align::Center)), actions);
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(egui::Id::new(if heading { "test-values-header" } else { "test-values-row" }), rect);
    });
}

fn grant_group<'a, T: Ord>(
    ui: &mut egui::Ui,
    title: &str,
    options: impl Iterator<Item = (&'a str, Vec<T>)>,
    set: &mut std::collections::BTreeSet<T>,
) {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 28.0;
        ui.spacing_mut().item_spacing.y = 4.0;
        let choices = |ui: &mut egui::Ui| {
            ui.horizontal_wrapped(|ui| {
                for (label, variants) in options {
                    let mut selected = variants.iter().any(|value| set.contains(value));
                    if ui.checkbox(&mut selected, label).changed() {
                        for value in variants {
                            if selected {
                                set.insert(value);
                            } else {
                                set.remove(&value);
                            }
                        }
                    }
                }
            });
        };
        if ui.available_width() >= 480.0 {
            ui.horizontal_top(|ui| {
                ui.add_sized(
                    [100.0, 28.0],
                    egui::Label::new(egui::RichText::new(title).strong()).halign(egui::Align::LEFT),
                );
                choices(ui);
            });
        } else {
            ui.strong(title);
            choices(ui);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_text_is_left_aligned_and_centered_with_aligned_add_button() {
        let app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        for width in [360.0, 900.0] {
            let mut rows = vec![];
            let mut add = egui::Rect::NOTHING;
            let mut delete = egui::Rect::NOTHING;
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 400.0))),
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    values_section_header(ui, "Werte", |ui| {
                        add = design::icon_button(ui, egui_phosphor::regular::PLUS, crate::tr!("Hinzufügen"), None).rect;
                    });
                    for heading in [true, false] {
                        values_row(ui, if heading { ["Key", "Wert", "Info"] } else { ["HOST", "22", "SSH"] },
                            heading, false, false, |ui| {
                                if !heading {
                                    design::icon_button(ui, egui_phosphor::regular::PENCIL_SIMPLE, crate::tr!("Bearbeiten"), None);
                                    delete = design::icon_button(ui, egui_phosphor::regular::TRASH, crate::tr!("Löschen"), None).rect;
                                }
                            });
                        rows.push(ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new(
                            if heading { "test-values-header" } else { "test-values-row" }
                        ))).unwrap());
                    }
                });
            });
            assert!((add.right() - delete.right()).abs() < 0.1);
            let text_width = rows[0].width()
                - 2.0 * design::ICON_BUTTON_SIZE
                - ctx.style().spacing.item_spacing.x
                - 5.0 * VALUES_TABLE_PADDING;
            let offsets = [0.0, text_width * 0.30 + VALUES_TABLE_PADDING,
                text_width * 0.57 + 2.0 * VALUES_TABLE_PADDING];
            for (row, labels) in rows.iter().zip([["Key", "Wert", "Info"], ["HOST", "22", "SSH"]]) {
                for (index, label) in labels.into_iter().enumerate() {
                    let text = output.shapes.iter().find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.job.text == label => Some(text),
                        _ => None,
                    }).unwrap_or_else(|| panic!("missing label: {label}"));
                    assert!((text.pos.x - row.left() - VALUES_TABLE_PADDING - offsets[index]).abs() < 0.1, "{label}");
                    assert!((text.pos.y + text.galley.rect.center().y - row.center().y).abs() < 0.1, "{label}");
                }
            }
        }
    }

    #[test]
    fn values_table_uses_full_width_and_single_centered_action_row() {
        let app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        for width in [360.0, 900.0] {
            let mut rows = vec![];
            let mut buttons = vec![];
            let output = ctx.run(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 400.0))),
                ..Default::default()
            }, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let available = ui.available_width();
                    for heading in [true, false] {
                        values_row(ui, ["A_VERY_LONG_KEY_THAT_MUST_BE_TRUNCATED", "long value ".repeat(30).as_str(), "first line\nsecond line"],
                            heading, false, false, |ui| {
                                if !heading {
                                    buttons.push(design::icon_button(ui, egui_phosphor::regular::PENCIL_SIMPLE, crate::tr!("Bearbeiten"), None).rect);
                                    buttons.push(design::icon_button(ui, egui_phosphor::regular::TRASH, crate::tr!("Löschen"), None).rect);
                                }
                            });
                        let rect = ctx.data(|data| data.get_temp::<egui::Rect>(egui::Id::new(
                            if heading { "test-values-header" } else { "test-values-row" }
                        ))).unwrap();
                        assert!((rect.width() - available).abs() < 0.1);
                        assert_eq!(rect.height(), design::LIST_ROW_HEIGHT);
                        rows.push(rect);
                    }
                });
            });
            assert_eq!(rows[0].x_range(), rows[1].x_range());
            assert!(buttons[0].right() < buttons[1].left());
            for button in buttons {
                assert!(rows[1].contains_rect(button));
                assert!((button.center().y - rows[1].center().y).abs() < 0.1);
            }
            let mut text = vec![];
            for shape in &output.shapes {
                crate::tests::shape_text(&shape.shape, &mut text);
            }
            assert!(text.iter().all(|text| !text.contains('\n')), "{text:?}");
            fn check_galleys(shape: &egui::Shape, truncated: &mut bool) {
                match shape {
                    egui::Shape::Vec(shapes) => for shape in shapes { check_galleys(shape, truncated); },
                    egui::Shape::Text(text) => {
                        assert_eq!(text.galley.rows.len(), 1);
                        *truncated |= text.galley.rows.iter().any(|row| row.glyphs.iter().any(|glyph| glyph.chr == '…'));
                    }
                    _ => {}
                }
            }
            let mut truncated = false;
            for shape in &output.shapes { check_galleys(&shape.shape, &mut truncated); }
            assert!(truncated);
        }
    }

    #[test]
    fn agent_grants_show_current_names_and_preserve_wire_roles() {
        let app = crate::tests::fixture();
        let mut command = app.snapshot.as_ref().unwrap().commands[0].clone();
        command.agent_spec.as_mut().unwrap().role = "direct".into();
        assert_eq!(crate::model::intent_run_role(&command), crate::tr!("Chat"));
        let ctx = app.backend.context().clone();
        let roles = factory_protocol::settings_values::AGENTS;
        let catalog = Catalog {
            entries: vec![], projects: vec![], workflows: vec![],
            agents: roles.iter().map(|role| (*role).to_owned()).collect(),
        };
        let mut form = Form::new(Kind::Value);
        form.input.grants.agents = catalog.agents.iter().cloned().collect();
        let original = form.input.grants.clone();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| form.show(ui, &catalog, false));
        });
        let mut text = vec![];
        for shape in &output.shapes {
            crate::tests::shape_text(&shape.shape, &mut text);
        }
        for name in ["Implementer", "Reviewer", "Integrator", "Chat",
            crate::tr!("Projekt-Engineer"), "Supervisor", "Orchestrator", "Memorizer"] {
            assert_eq!(text.iter().filter(|label| label.as_str() == name).count(), 1, "{name}: {text:?}");
        }
        for role in roles {
            assert!(!text.iter().any(|label| label == role), "raw role displayed: {role}");
        }
        assert_eq!(form.input.grants, original);
        assert_eq!(serde_json::from_value::<Save>(json!(form.input)).unwrap().grants, original);
        assert_eq!(agent_name("future-role"), "future-role");
        let choices = agent_choices(&catalog.agents);
        assert_eq!(choices.iter().find(|(name, _)| *name == "Orchestrator").unwrap().1,
            ["orchestrator", "orchestrator-question"]);
        assert_eq!(choices.iter().find(|(name, _)| *name == "Memorizer").unwrap().1,
            ["orchestrator-memory", "memorizer"]);
    }

    #[test]
    fn values_write_failure_keeps_the_form_and_success_accepts_a_fresh_list() {
        let mut app = crate::tests::fixture();
        let project = app.project().unwrap().id;
        let mut view = View::test_catalog(project);
        let mut edit = Form::new(Kind::Secret);
        edit.input.key = "TOKEN".into();
        edit.input.description = "Test secret".into();
        assert!(edit.validation_error().is_some());
        edit.input.value = Some("fixture-secret".into());
        assert!(edit.validation_error().is_none());
        view.dialog = Some(Dialog::Edit(edit));

        let ctx = app.backend.context().clone();
        let mut reply = |view: &mut View, read, result| {
            let (send, receive) = tokio::sync::oneshot::channel();
            view.error = None;
            view.pending = Some((read, receive));
            send.send(result).unwrap();
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let bottom = ui.max_rect().bottom();
                    view.show(ui, &mut app, Some(project), bottom);
                });
            });
        };

        reply(&mut view, false, Err(Failure { message: "Key already exists".into(), uncertain: false }));
        let Some(Dialog::Edit(edit)) = &view.dialog else { panic!("Draft was closed") };
        assert_eq!(edit.input.value.as_deref(), Some("fixture-secret"));
        assert_eq!(view.error.as_deref(), Some("Key already exists"));

        reply(&mut view, false, Ok(json!({})));
        assert!(!view.dialog_open());
        let fresh = json!({
            "entries": [{"key": "TOKEN", "kind": "secret", "description": "Test secret",
                "grants": {}, "shadows_factory": false}],
            "projects": [], "agents": [], "workflows": []
        });
        reply(&mut view, true, Ok(fresh));
        let entry = &view.catalog.unwrap().entries[0];
        let edit = Form::edit(entry);
        assert_eq!(edit.old.as_deref(), Some("TOKEN"));
        assert!(edit.input.value.is_none());
        assert!(edit.validation_error().is_none());
    }
}
