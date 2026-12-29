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
) -> Option<(factory_protocol::SubmitTask, Option<ModelSelection>, Option<Vec<String>>)> {
    match path {
        "/v1/tasks/submit" => serde_json::from_value(value.clone())
            .ok()
            .map(|task| (task, None, None)),
        p if p == "/v1/tasks/submit-with-model" || p.starts_with("/v1/directs/") && p.contains("/finish/intent/") => {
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
        p if p == "/v1/tasks/submit-with-model" || p.starts_with("/v1/directs/") && p.contains("/finish/intent/") => value.get("submission")?.get("task"),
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
    let title = catalog.iter().find(|access|access.id == model.access_id)
        .and_then(|access|access.details.get(&model.model_id)).map_or(model.model_id.as_str(),|details|details.name.as_str());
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
    let rows = 1 + catalog.iter().map(|access| access.models.len()).sum::<usize>();
    let response = ui.add_enabled_ui(blocked.is_none(), |ui|
        design::row_dropdown(ui, id, &selected, width, rows, |ui| {
            if design::navigation_row(ui, inherited, value.is_none(), None).clicked() {
                changed |= value.take().is_some();
                ui.close();
            }
            for access in catalog {
                for model in &access.models {
                    let next = ModelSelection {
                        access_id: access.id.clone(),
                        model_id: model.clone(),
                    };
                    let title = label(catalog, &next);
                    if design::navigation_row(ui, &title, value.as_ref() == Some(&next), None)
                        .on_hover_text(title)
                        .clicked()
                    {
                        changed |= value.as_ref() != Some(&next);
                        *value = Some(next);
                        ui.close();
                    }
                }
            }
        })).inner;
    design::action_tooltip(ui, response, blocked);
    changed
}

pub(super) fn name_blocked(name: &str, duplicate: bool) -> Option<&'static str> {
    name.is_empty().then_some(crate::tr!("Gib einen Namen ein."))
        .or((name.len() > 120 || name.chars().any(char::is_control)).then_some(crate::tr!("Der Name darf höchstens 120 Bytes und keine Steuerzeichen enthalten.")))
        .or(duplicate.then_some(crate::tr!("Dieser Name ist bereits vergeben.")))
}

pub(super) fn roles(ui: &mut egui::Ui, scope: &str, catalog: &[ModelAccess], models: &mut RoleModels,
    preferences: &mut ReasoningPreferences, inherited: &RoleModels, default: Option<&ModelSelection>, blocked: Option<&str>) {
    for (name,key,selection,parent) in [
        ("Orchestrator","orchestrator",&mut models.orchestrator,&inherited.orchestrator),
        ("Implementer","implementer",&mut models.implementer,&inherited.implementer),
        ("Reviewer","reviewer",&mut models.reviewer,&inherited.reviewer),
        ("Supervisor","supervisor",&mut models.supervisor,&inherited.supervisor),
        ("Memorizer","memorizer",&mut models.memorizer,&inherited.memorizer),
        ("Integrator","merger",&mut models.merger,&inherited.merger),
    ] {
        let reasoning = preferences.entry(key.into()).or_default();
        design::settings_field(ui, name, |ui| {
            if choice(ui, (scope, name), catalog, selection, "Default", blocked) {
                normalize_reasoning(catalog,selection.as_ref().or(parent.as_ref()).or(default),reasoning);
            }
        });
        design::settings_field(ui, crate::tr!("Reasoning"), |ui| {
            reasoning_choice(ui,(scope,key,"reasoning"),catalog,selection.as_ref().or(parent.as_ref()).or(default),reasoning,blocked);
        });
    }
    preferences.retain(|_,value| !value.is_inherited());
}
