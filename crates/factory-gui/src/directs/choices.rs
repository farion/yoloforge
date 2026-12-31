use super::*;

pub(crate) fn show_initial_choices(
    ui: &mut egui::Ui,
    app: &mut App,
    index: usize,
    direct: &Direct,
) {
    const GAP: f32 = 8.0;
    let viewport = ui.max_rect();
    let width = viewport.width().min(600.0);
    let padding = ui.spacing().button_padding;
    let mcp_width = ui
        .painter()
        .layout_no_wrap(
            "MCPs".into(),
            egui::TextStyle::Button.resolve(ui.style()),
            MUTED,
        )
        .size()
        .x
        + 2.0 * padding.x;
    let control_height = ui
        .text_style_height(&egui::TextStyle::Button)
        .max(ui.spacing().icon_width)
        + 2.0 * padding.y;
    // Both dropdowns keep room for their value and caret. Stack the controls
    // when the transcript is too narrow for the full row.
    let stacked = width < 3.0 * 132.0 + mcp_width + 3.0 * GAP;
    let height = control_height.max(ui.spacing().interact_size.y);
    let hint_height = ui.text_style_height(&egui::TextStyle::Body);
    let controls_height = if stacked {
        4.0 * height + 3.0 * GAP
    } else {
        height
    };
    let top =
        (viewport.center().y - (hint_height + GAP + controls_height) / 2.0).max(viewport.top());
    let rect = |x, y, w, h| egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h));
    let left = viewport.center().x - width / 2.0;
    let mut hint = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("direct-start-hint")
            .max_rect(rect(left, top, width, hint_height))
            .layout(egui::Layout::top_down(egui::Align::Center)),
    );
    hint.add(
        egui::Label::new(egui::RichText::new(crate::tr!("Starte mit prompten ...")).color(MUTED))
            .truncate(),
    );

    let row_top = top + hint_height + GAP;
    let dropdown_width = if stacked {
        width.min(220.0)
    } else {
        (width - mcp_width - 3.0 * GAP) / 3.0
    };
    let slots = if stacked {
        [
            dropdown_width,
            dropdown_width,
            dropdown_width,
            mcp_width.min(width),
        ]
        .map(|w| (viewport.center().x - w / 2.0, w))
    } else {
        [
            (left, dropdown_width),
            (left + dropdown_width + GAP, dropdown_width),
            (left + 2.0 * (dropdown_width + GAP), dropdown_width),
            (left + width - mcp_width, mcp_width),
        ]
    };
    let controls = std::array::from_fn(|i| {
        let (x, w) = slots[i];
        let y = row_top
            + if stacked {
                i as f32 * (height + GAP)
            } else {
                0.0
            };
        let mut cell = ui.new_child(
            egui::UiBuilder::new()
                .id_salt(("direct-start-control", i))
                .max_rect(rect(x, y, w, height))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        cell.spacing_mut().interact_size.y = height;
        cell
    });
    initial_choices(Some(controls), app, index, direct);
}

pub(super) fn initial_choices(
    controls: Option<[egui::Ui; 4]>,
    app: &mut App,
    index: usize,
    direct: &Direct,
) -> Option<DirectSelection> {
    if direct.selection.is_some() || direct.state == DirectState::Archived {
        return None;
    }
    let s = app.snapshot.clone()?;
    let project = s.projects.iter().find(|p| p.id == direct.project_id)?;
    let factory_engineer = direct.release_agent
        && server_supports(&s, factory_protocol::releases::FACTORY_ENGINEER_CAPABILITY);
    let runners = s
        .runners
        .iter()
        .filter(|r| {
            r.connection == ConnectionState::Online
                && matches!(r.opencode, OpenCodeStatus::Ready { .. })
                && (!direct.release_agent
                    || app.releases.overviews.get(&project.id).is_some_and(|o| {
                        o.runners
                            .iter()
                            .any(|candidate| candidate.id == r.id && candidate.agent_ready)
                    }))
                && r.capabilities.iter().any(|cap| cap == CAPABILITY)
        })
        .collect::<Vec<_>>();
    let default = if factory_engineer {
        Some(FACTORY_EXECUTOR_ID.parse().expect("Factory actor"))
    } else {
        project
            .setup
            .as_ref()
            .map(|setup| setup.runner_id)
            .filter(|id| runners.iter().any(|r| r.id == *id))
            .or_else(|| runners.first().map(|r| r.id))
    };
    let mut options = std::mem::take(&mut app.tabs[index].direct_options);
    let selected = if factory_engineer {
        default
    } else {
        options.runner.or(default)
    };
    if let Some([mut runner_ui, mut model_ui, mut reasoning_ui, mut mcps_ui]) = controls {
        let blocked = design::offline(app.online).or(design::pending(pending(
            app,
            &format!("/v1/directs/{}/prompt", direct.id),
        )));
        let runner_name = runners
            .iter()
            .find(|r| Some(r.id) == selected)
            .map_or(crate::tr!("Kein verfügbarer Runner"), |r| r.name.as_str());
        let runner_width = runner_ui.available_width();
        if factory_engineer {
            runner_ui.label("Factory");
        } else {
            runner_ui.add_enabled_ui(blocked.is_none(), |ui| {
                let runner = design::row_dropdown(
                    ui,
                    ("direct-runner", direct.id),
                    runner_name,
                    runner_width,
                    runners.len(),
                    |ui| {
                        for runner in &runners {
                            if design::navigation_row(
                                ui,
                                &runner.name,
                                selected == Some(runner.id),
                                None,
                            )
                            .on_hover_text(&runner.name)
                            .clicked()
                            {
                                options.runner = Some(runner.id);
                                ui.close();
                            }
                        }
                    },
                );
                #[cfg(test)]
                ui.data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new("test-direct-runner"),
                        (runner.id, runner.rect),
                    )
                });
                design::disabled_tooltip(runner, blocked);
            });
        }
        let model_width = model_ui.available_width();
        let catalog = app.models.ready_catalog();
        if crate::model_settings::choice_with_width(
            &mut model_ui,
            ("direct-model", direct.id),
            &catalog,
            &mut options.model,
            "Default",
            blocked,
            model_width,
        ) {
            crate::model_settings::normalize_reasoning(
                &catalog,
                options.model.as_ref().or_else(|| {
                    crate::model_settings::effective_implementer(app, direct.project_id)
                }),
                &mut options.reasoning,
            );
        }
        crate::model_settings::reasoning_choice(
            &mut reasoning_ui,
            ("direct-reasoning", direct.id),
            &catalog,
            options
                .model
                .as_ref()
                .or_else(|| crate::model_settings::effective_implementer(app, direct.project_id)),
            &mut options.reasoning,
            blocked,
        );
        let mcps_size = mcps_ui.available_size();
        mcps_ui.add_enabled_ui(blocked.is_none(), |ui| {
            let mcps = egui::containers::menu::MenuButton::from_button(
                egui::Button::new("MCPs").min_size(mcps_size).truncate(),
            )
            .config(
                egui::containers::menu::MenuConfig::new()
                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
            )
            .ui(ui, |ui| {
                crate::mcp_settings::task_choices(ui, app, direct.project_id, &mut options.mcps);
            })
            .0
            .on_hover_cursor(egui::CursorIcon::PointingHand);
            design::disabled_tooltip(mcps, blocked);
        });
    }
    crate::mcp_settings::reconcile_selection(app, direct.project_id, &mut options.mcps);
    let selection = selected
        .filter(|id| factory_engineer || runners.iter().any(|r| r.id == *id))
        .map(|runner_id| DirectSelection {
            runner_id,
            model: options.model.clone(),
            reasoning: options.reasoning.clone(),
            optional_mcps: options.mcps.clone(),
        });
    app.tabs[index].direct_options = options;
    selection
}
