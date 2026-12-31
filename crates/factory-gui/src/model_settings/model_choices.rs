use super::*;

pub fn ephemeral(app: &mut App, method: &str, path: String, body: Value) -> u64 {
    let id = app.next_request;
    app.next_request += 1;
    app.in_flight.insert(id);
    // OAuth attempt responses and codes must never enter the durable outbox.
    app.backend.request(id, method.into(), path, body);
    id
}

pub fn submitted(
    path: &str,
    value: &Value,
) -> Option<(
    factory_protocol::SubmitTask,
    Option<ModelSelection>,
    Option<Vec<String>>,
)> {
    match path {
        "/v1/tasks/submit" => serde_json::from_value(value.clone())
            .ok()
            .map(|task| (task, None, None)),
        p if p == "/v1/tasks/submit-with-model"
            || p.starts_with("/v1/directs/") && p.contains("/finish/intent/") =>
        {
            serde_json::from_value::<SubmitTaskWithModel>(value.clone())
                .ok()
                .map(|body| (body.submission, body.implementer, body.local_mcps))
        }
        _ => None,
    }
}

pub fn pending_task<'a>(path: &str, value: &'a Value) -> Option<&'a Value> {
    match path {
        "/v1/tasks/submit" => value.get("task"),
        p if p == "/v1/tasks/submit-with-model"
            || p.starts_with("/v1/directs/") && p.contains("/finish/intent/") =>
        {
            value.get("submission")?.get("task")
        }
        _ => None,
    }
}

pub fn effective_implementer(app: &App, project: ProjectId) -> Option<&ModelSelection> {
    let models = app.models.factory.value.as_ref()?;
    let project = app.models.projects.get(&project)?.value.as_ref()?;
    project
        .roles
        .implementer
        .as_ref()
        .or(models.roles.implementer.as_ref())
        .or(models.default_model.as_ref())
}

pub(crate) fn provider_name<'a>(catalog: &'a [ModelAccess], access_id: &str) -> Option<&'a str> {
    catalog
        .iter()
        .find(|a| a.id == access_id)
        .map(|a| a.name.as_str())
}

pub(crate) fn provider_label(access_id: &str, provider_id: &str) -> Option<&'static str> {
    Provider::of(access_id, provider_id).map(Provider::label)
}

pub fn label(catalog: &[ModelAccess], model: &ModelSelection) -> String {
    let name = provider_name(catalog, &model.access_id).unwrap_or(&model.access_id);
    let title = catalog
        .iter()
        .find(|access| access.id == model.access_id)
        .and_then(|access| access.details.get(&model.model_id))
        .map_or(model.model_id.as_str(), |details| details.name.as_str());
    format!("{title} / {name}")
}

pub fn choice(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    catalog: &[ModelAccess],
    value: &mut Option<ModelSelection>,
    inherited: &str,
    blocked: Option<&str>,
) -> bool {
    let width = ui.available_width().clamp(132.0, 420.0);
    choice_with_width(ui, id, catalog, value, inherited, blocked, width)
}

pub(crate) fn choice_with_width(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    catalog: &[ModelAccess],
    value: &mut Option<ModelSelection>,
    inherited: &str,
    blocked: Option<&str>,
    width: f32,
) -> bool {
    let mut changed = false;
    let selected = value
        .as_ref()
        .map_or_else(|| inherited.into(), |model| label(catalog, model));
    let options: Vec<_> = catalog
        .iter()
        .flat_map(|access| {
            access.models.iter().map(|model| {
                let selection = ModelSelection {
                    access_id: access.id.clone(),
                    model_id: model.clone(),
                };
                let title = label(catalog, &selection);
                (selection, title)
            })
        })
        .collect();
    let text_width = std::iter::once(inherited)
        .chain(options.iter().map(|(_, title)| title.as_str()))
        .map(|title| {
            ui.painter()
                .layout_no_wrap(
                    title.into(),
                    egui::FontId::proportional(16.0),
                    egui::Color32::WHITE,
                )
                .size()
                .x
        })
        .fold(0.0_f32, f32::max);
    // Match navigation rows' text padding and reserve the popup frame and scrollbar.
    let popup_width = width.max(
        text_width
            + 28.0
            + egui::Frame::popup(ui.style()).total_margin().sum().x
            + ui.spacing().scroll.allocated_width(),
    );
    let rows = 1 + options.len();
    let response = ui
        .add_enabled_ui(blocked.is_none(), |ui| {
            design::row_dropdown_with_popup_width(
                ui,
                id,
                &selected,
                width,
                popup_width,
                rows,
                |ui| {
                    if design::navigation_row(ui, inherited, value.is_none(), None).clicked() {
                        changed |= value.take().is_some();
                        ui.close();
                    }
                    for (next, title) in options {
                        if design::navigation_row(ui, &title, value.as_ref() == Some(&next), None)
                            .clicked()
                        {
                            changed |= value.as_ref() != Some(&next);
                            *value = Some(next);
                            ui.close();
                        }
                    }
                },
            )
        })
        .inner;
    #[cfg(test)]
    ui.data_mut(|d| {
        d.insert_temp(
            egui::Id::new("test-model-choice"),
            (response.id, response.rect),
        )
    });
    design::action_tooltip(ui, response, blocked);
    changed
}

pub(super) fn name_blocked(name: &str, duplicate: bool) -> Option<&'static str> {
    name.is_empty()
        .then_some(crate::tr!("Gib einen Namen ein."))
        .or(
            (name.len() > 120 || name.chars().any(char::is_control)).then_some(crate::tr!(
                "Der Name darf höchstens 120 Bytes und keine Steuerzeichen enthalten."
            )),
        )
        .or(duplicate.then_some(crate::tr!("Dieser Name ist bereits vergeben.")))
}

pub(super) fn roles(
    ui: &mut egui::Ui,
    scope: &str,
    catalog: &[ModelAccess],
    models: &mut RoleModels,
    preferences: &mut ReasoningPreferences,
    inherited: &RoleModels,
    default: Option<&ModelSelection>,
    blocked: Option<&str>,
) {
    for (name, key, selection, parent) in [
        (
            "Orchestrator",
            "orchestrator",
            &mut models.orchestrator,
            &inherited.orchestrator,
        ),
        (
            "Implementer",
            "implementer",
            &mut models.implementer,
            &inherited.implementer,
        ),
        (
            "Reviewer",
            "reviewer",
            &mut models.reviewer,
            &inherited.reviewer,
        ),
        (
            "Supervisor",
            "supervisor",
            &mut models.supervisor,
            &inherited.supervisor,
        ),
        (
            "Memorizer",
            "memorizer",
            &mut models.memorizer,
            &inherited.memorizer,
        ),
        (
            "Integrator",
            "merger",
            &mut models.merger,
            &inherited.merger,
        ),
    ] {
        let reasoning = preferences.entry(key.into()).or_default();
        model_reasoning_row(
            ui,
            (scope, key),
            name,
            catalog,
            selection,
            reasoning,
            parent.as_ref().or(default),
            "Default",
            blocked,
        );
    }
    preferences.retain(|_, value| !value.is_inherited());
}

/// Keep each model and its reasoning preference on the same baseline.
pub(super) fn model_reasoning_row(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    name: &str,
    catalog: &[ModelAccess],
    selection: &mut Option<ModelSelection>,
    reasoning: &mut Reasoning,
    inherited_model: Option<&ModelSelection>,
    inherited_label: &str,
    blocked: Option<&str>,
) {
    let id = egui::Id::new(id);
    let gap = 16.0;
    let width = (ui.available_width() - gap).max(0.0).min(640.0);
    let model_width = width * 0.65625;
    let reasoning_width = width - model_width;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.allocate_ui_with_layout(
            egui::vec2(model_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                design::settings_field(ui, name, |ui| {
                    if choice_with_width(
                        ui,
                        id.with("model"),
                        catalog,
                        selection,
                        inherited_label,
                        blocked,
                        model_width,
                    ) {
                        normalize_reasoning(
                            catalog,
                            selection.as_ref().or(inherited_model),
                            reasoning,
                        );
                    }
                });
            },
        );
        ui.allocate_ui_with_layout(
            egui::vec2(reasoning_width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                design::settings_field(ui, crate::tr!("Reasoning"), |ui| {
                    reasoning_choice(
                        ui,
                        id.with("reasoning"),
                        catalog,
                        selection.as_ref().or(inherited_model),
                        reasoning,
                        blocked,
                    );
                });
            },
        );
    });
    #[cfg(test)]
    ui.data_mut(|d| {
        let model = d
            .get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-model-choice"))
            .unwrap();
        let reasoning = d
            .get_temp::<(egui::Id, egui::Rect)>(egui::Id::new("test-reasoning-choice"))
            .unwrap();
        d.insert_temp(id.with("test-fields"), (model.1, reasoning.1));
    });
}
