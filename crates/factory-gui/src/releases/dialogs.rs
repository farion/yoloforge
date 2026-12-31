//! Release form and live-output dialogs.
use super::*;

pub(super) fn show_output(ctx: &egui::Context, app: &mut App, project: ProjectId, id: RequestId) {
    let outer = ctx.content_rect().shrink(design::DIALOG_OUTER_GAP);
    let outer = egui::Rect::from_center_size(
        outer.center(),
        egui::vec2(outer.width().min(1100.0), outer.height()),
    );
    let frame = egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING);
    let size = (outer.size() - frame.total_margin().sum()).max(egui::Vec2::ZERO);
    let unavailable = blocked(app);
    let stopping = design::pending(pending_write(app, "DELETE", &detail_path(project, id)));
    let detail = app.releases.details.get(&(project, id));
    let run = detail.map(|d| &d.release).or_else(|| {
        app.releases
            .overviews
            .get(&project)?
            .history
            .iter()
            .find(|r| r.id == id)
    });
    let mut cancel = false;
    let modal_id = egui::Id::new(("release-output", project, id));
    let modal = egui::Modal::new(modal_id)
        .area(
            egui::Modal::default_area(modal_id)
                .anchor(egui::Align2::LEFT_TOP, egui::Vec2::ZERO)
                .constrain_to(outer)
                .default_size(outer.size())
                .fade_in(false),
        )
        .frame(frame)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("output").max_rect(rect));
            let title = run
                .and_then(Release::display_tag)
                .unwrap_or(crate::tr!("Release-Log"));
            let close = design::dialog_header(&mut ui, title).clicked();
            if let Some(run) = run {
                let runner = app
                    .snapshot
                    .as_ref()
                    .and_then(|s| s.runners.iter().find(|r| r.id == run.runner))
                    .map_or_else(|| run.runner.to_string(), |r| r.name.clone());
                ui.horizontal_wrapped(|ui| {
                    let (status, color) = pill(run.status, run.cancel_requested);
                    crate::app::status_badge(ui, status, color);
                    ui.label(runner);
                    if let Some(duration) = duration_label(run) {
                        ui.label(duration);
                    }
                    if run.status == Status::Running && !run.cancel_requested {
                        cancel = design::button(
                            ui,
                            egui::Button::new(crate::tr!("Release abbrechen …")),
                            unavailable.or(stopping),
                        )
                        .clicked();
                    }
                });
            }
            ui.separator();
            let console = egui::Rect::from_min_max(ui.next_widget_position(), rect.max);
            ui.painter().rect_filled(console, 0, egui::Color32::BLACK);
            egui::ScrollArea::vertical()
                .id_salt("release-log")
                .max_height(console.height().max(0.0))
                .min_scrolled_height(0.0)
                .scroll_source(egui::scroll_area::ScrollSource {
                    drag: false,
                    ..Default::default()
                })
                .stick_to_bottom(run.is_some_and(|run| run.status == Status::Running))
                .auto_shrink([false, false])
                .show(&mut ui, |ui| {
                    egui::Frame::new().inner_margin(10).show(ui, |ui| {
                        let Some(detail) = detail else {
                            if let Some(reason) = unavailable {
                                ui.label(reason);
                            } else if app
                                .releases
                                .errors
                                .contains(&Operation::Detail(project, id))
                            {
                                ui.label(crate::tr!("Release-Log konnte nicht geladen werden."));
                            } else {
                                crate::skeleton::show(ui, crate::skeleton::Kind::History);
                            }
                            return;
                        };
                        let run = &detail.release;
                        crate::conversation::activity_prefix(
                            ui,
                            run.status == Status::Running,
                            |ui| {
                                ui.label(crate::tr!("Script-Version: {}", run.script));
                            },
                        );
                        if let Some(commit) = &run.checkout_commit {
                            ui.label(crate::tr!("Checkout beim Start: {}", commit));
                            if run.checkout_dirty == Some(true) {
                                ui.label(crate::tr!("Der Checkout enthielt lokale Änderungen."));
                            }
                        }
                        if run.status == Status::Failed
                            && detail.log.contains("Runner connection lost.")
                        {
                            ui.label(crate::tr!(
                                "Runner nicht erreichbar. Das Skript kann noch laufen."
                            ));
                        }
                        for (key, value) in &run.attributes {
                            ui.label(format!("{key}: {value}"));
                        }
                        ui.separator();
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&detail.log)
                                    .font(egui::FontId::monospace(
                                        crate::conversation::CLI_FONT_SIZE,
                                    ))
                                    .color(crate::conversation::TEXT),
                            )
                            .wrap()
                            .selectable(true),
                        );
                    });
                });
            close
        });
    if modal.inner || modal.should_close() {
        app.releases.output = None;
    } else if cancel {
        app.releases.cancelling = Some((project, id));
    }
}

pub(crate) fn show_dialog(ctx: &egui::Context, app: &mut App) {
    if let Some((project, id)) = app.releases.cancelling {
        let unavailable = blocked(app);
        let (close, submit) = compact_dialog(
            ctx,
            "cancel-release",
            crate::tr!("Release abbrechen"),
            crate::tr!("Release abbrechen"),
            |ui| {
                ui.label(crate::tr!(
                    "Bereits ausgeführte Schritte werden nicht rückgängig gemacht."
                ));
                unavailable
            },
        );
        if close || submit {
            app.releases.cancelling = None;
        }
        if submit {
            app.write(
                crate::tr!("Release abbrechen …"),
                "DELETE",
                detail_path(project, id),
                Value::Null,
            );
        }
        return;
    }
    let Some(project) = app.releases.modal else {
        if let Some((project, id)) = app.releases.output {
            if foreground_project(app) == Some(project) {
                show_output(ctx, app, project, id);
            } else {
                app.releases.output = None;
            }
        }
        return;
    };
    let unavailable = blocked(app);
    let online = unavailable.is_none();
    let refresh_error = overview_error(app, project);
    let pending = pending_write(app, "POST", &start_path(project));
    let Some(draft) = app.releases.drafts.get_mut(&project) else {
        return;
    };
    let overview = app.releases.overviews.get(&project);
    if !pending && refresh_error.is_none() {
        if let Some(definition) = overview
            .into_iter()
            .flat_map(|o| &o.runners)
            .find_map(configuration)
        {
            draft.refresh(definition.clone());
        }
    }
    let runners = overview
        .into_iter()
        .flat_map(|o| o.runners.iter())
        .cloned()
        .collect::<Vec<_>>();
    let (close, submit) = compact_dialog(
        ctx,
        "new-release",
        crate::tr!("Neues Release"),
        crate::tr!("Release starten"),
        |ui| {
            ui.label(crate::tr!("Script-Version: {}", draft.definition.script));
            if let Some(message) = refresh_error {
                ui.colored_label(RED, message);
            } else if online && runners.is_empty() {
                ui.label(crate::tr!("Kein Runner online."));
            }
            design::action_scope(ui, design::pending(pending), |ui| {
                fields(ui, draft, &runners)
            });
            unavailable
                .or(design::pending(pending))
                .or(refresh_error)
                .or(runners
                    .is_empty()
                    .then_some(crate::tr!("Kein Runner online.")))
                .or(overview.and_then(busy_reason))
                .or((draft.definition.manifest.runner_selection
                    && !runners.iter().any(|r| Some(r.id) == draft.runner))
                .then_some(crate::tr!("Wähle einen verfügbaren Runner aus.")))
                .or_else(|| draft.values().err())
        },
    );
    if close {
        app.releases.modal = None;
    }
    if submit {
        let Ok(attributes) = draft.values() else {
            return;
        };
        let start = Start {
            request_id: RequestId::new(),
            script: draft.definition.script.clone(),
            manifest_blob: draft.definition.manifest_blob.clone(),
            runner: draft.runner,
            attributes,
        };
        app.write(
            crate::tr!("Release starten"),
            "POST",
            start_path(project),
            json!(start),
        );
    }
}

pub(super) fn fields(ui: &mut egui::Ui, draft: &mut Draft, runners: &[AvailableRunner]) {
    if draft.definition.manifest.attributes.is_empty()
        && !draft.definition.manifest.runner_selection
    {
        ui.label(crate::tr!(
            "Das Release-Script wird sofort ausgeführt. Möchtest du fortfahren?"
        ));
    }
    if draft.definition.manifest.runner_selection {
        design::settings_field(ui, "Runner", |ui| {
            let name = runners
                .iter()
                .find(|r| Some(r.id) == draft.runner)
                .map_or(crate::tr!("Runner auswählen"), |r| r.name.as_str());
            let selector = design::row_dropdown(
                ui,
                "release-runner",
                name,
                ui.available_width(),
                runners.len(),
                |ui| {
                    for runner in runners {
                        if design::navigation_row(
                            ui,
                            &runner.name,
                            draft.runner == Some(runner.id),
                            None,
                        )
                        .clicked()
                        {
                            draft.runner = Some(runner.id);
                            ui.close();
                        }
                    }
                },
            );
            #[cfg(test)]
            ui.data_mut(|d| {
                d.insert_temp(
                    egui::Id::new("test-release-runner"),
                    (selector.id, selector.rect),
                )
            });
            design::action_tooltip(ui, selector, None);
        });
    }
    for a in &draft.definition.manifest.attributes {
        let label = if a.required {
            format!("{} *", a.label)
        } else {
            a.label.clone()
        };
        ui.push_id(&a.key, |ui| match a.kind {
            AttributeKind::Checkbox => {
                let mut checked = draft.input[&a.key].as_bool().unwrap_or(false);
                design::action_widget(ui, egui::Checkbox::new(&mut checked, label), None);
                draft.input.insert(a.key.clone(), json!(checked));
                ui.add_space(design::SETTINGS_FIELD_GAP);
            }
            AttributeKind::Text => design::settings_field(ui, &label, |ui| {
                let mut value = draft.input[&a.key].as_str().unwrap_or_default().to_owned();
                ui.add(design::singleline(&mut value).desired_width(f32::INFINITY));
                draft.input.insert(a.key.clone(), json!(value));
            }),
            AttributeKind::Number => design::settings_field(ui, &label, |ui| {
                if let Some(value) = draft.numbers.get_mut(&a.key) {
                    ui.add(design::singleline(value).desired_width(f32::INFINITY));
                    if !value.trim().is_empty()
                        && !serde_json::from_str::<Value>(value.trim()).is_ok_and(|v| v.is_number())
                    {
                        ui.label(crate::tr!("Bitte eine Zahl eingeben."));
                    }
                }
            }),
            AttributeKind::Choice => design::settings_field(ui, &label, |ui| {
                if let Some(value) = draft.input.get_mut(&a.key) {
                    let name = value.as_str().unwrap_or(crate::tr!("Auswählen"));
                    let selector = egui::ComboBox::from_id_salt("choice")
                        .selected_text(name)
                        .show_ui(ui, |ui| {
                            if !a.required {
                                ui.selectable_value(
                                    value,
                                    Value::Null,
                                    crate::tr!("Keine Auswahl"),
                                );
                            }
                            for option in &a.options {
                                ui.selectable_value(value, json!(option), option);
                            }
                        })
                        .response
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    design::action_tooltip(ui, selector, None);
                }
            }),
        });
    }
}

pub(super) fn compact_dialog(
    ctx: &egui::Context,
    id: &str,
    title: &str,
    action: &str,
    body: impl FnOnce(&mut egui::Ui) -> Option<&'static str>,
) -> (bool, bool) {
    let viewport = ctx.content_rect();
    let frame = egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING);
    let size = design::dialog_content_size(viewport.size());
    let mut close = false;
    let mut submit = false;
    let modal = egui::Modal::new(egui::Id::new(id))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(size.x.min(440.0));
            let header = design::dialog_header(ui, title);
            close = header.clicked();
            let body_height = (size.y - ui.min_rect().height() - 68.0).max(24.0);
            let response = egui::ScrollArea::vertical()
                .max_height(body_height)
                .min_scrolled_height(0.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let blocked = body(ui);
                    (blocked, ui.min_rect().bottom())
                });
            ui.separator();
            design::dialog_footer(ui, |ui| {
                let button = design::accent_button(
                    ui,
                    egui::Button::new(action),
                    response.inner.0,
                    BLUE.gamma_multiply(0.7),
                );
                submit = button.clicked();
                close |= ui.button(crate::tr!("Schließen")).clicked();
                #[cfg(test)]
                ctx.data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new("test-release-dialog-gap"),
                        button.rect.top() - response.inner.1,
                    )
                });
            });
        });
    #[cfg(test)]
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::new("test-release-dialog-rect"),
            modal.response.rect,
        )
    });
    (close || modal.should_close(), submit)
}
