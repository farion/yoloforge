use super::*;
use factory_protocol::models::Reasoning;

pub(crate) fn reasoning_choice(
    ui: &mut egui::Ui,
    id: impl std::hash::Hash,
    catalog: &[ModelAccess],
    model: Option<&ModelSelection>,
    value: &mut Reasoning,
    blocked: Option<&str>,
) -> bool {
    let details = model.and_then(|model| {
        catalog
            .iter()
            .find(|access| access.id == model.access_id)
            .and_then(|access| access.details.get(&model.model_id))
    });
    let variants = details
        .map(|details| details.variants.as_slice())
        .unwrap_or_default();
    let mut changed = false;
    if details.is_some()
        && value
            .variant()
            .is_some_and(|id| !variants.iter().any(|variant| variant == id))
    {
        *value = Reasoning::ModelDefault;
        changed = true;
    }
    let label = match value {
        Reasoning::Inherit => crate::tr!("Erben"),
        Reasoning::ModelDefault => crate::tr!("Modellstandard"),
        Reasoning::Variant { id } => id.as_str(),
    }
    .to_owned();
    let disabled = blocked
        .or(details.is_none().then_some(crate::tr!("Für dieses Modell fehlen noch die OpenCode-Katalogdaten. Der Provider-Katalog wird im Hintergrund aktualisiert.")))
        .or(variants.is_empty().then_some(crate::tr!("Dieses Modell bietet keine Reasoning-Auswahl.")));
    let width = ui.available_width().clamp(110.0, 220.0);
    let response = ui
        .add_enabled_ui(disabled.is_none(), |ui| {
            design::row_dropdown(ui, id, &label, width, variants.len() + 2, |ui| {
                for (next, label) in [
                    (Reasoning::Inherit, crate::tr!("Erben")),
                    (Reasoning::ModelDefault, crate::tr!("Modellstandard")),
                ]
                .into_iter()
                .chain(
                    variants
                        .iter()
                        .map(|id| (Reasoning::Variant { id: id.clone() }, id.as_str())),
                ) {
                    if design::navigation_row(ui, label, *value == next, None).clicked() {
                        changed |= *value != next;
                        *value = next;
                        ui.close();
                    }
                }
            })
        })
        .inner;
    #[cfg(test)]
    ui.data_mut(|d| {
        d.insert_temp(
            egui::Id::new("test-reasoning-choice"),
            (response.id, response.rect),
        )
    });
    design::disabled_tooltip(response, disabled);
    changed
}

pub(crate) fn normalize_reasoning(
    catalog: &[ModelAccess],
    model: Option<&ModelSelection>,
    value: &mut Reasoning,
) {
    if let Reasoning::Variant { id } = value {
        if !model
            .and_then(|model| {
                catalog
                    .iter()
                    .find(|access| access.id == model.access_id)
                    .and_then(|access| access.details.get(&model.model_id))
            })
            .is_some_and(|details| details.variants.contains(id))
        {
            *value = Reasoning::ModelDefault;
        }
    }
}

pub(crate) fn execution_label(
    catalog: &[ModelAccess],
    model: &ModelSelection,
    variant: Option<&str>,
) -> String {
    let name = model_choices::provider_name(catalog, &model.access_id).unwrap_or(&model.access_id);
    format!(
        "{} / {} / {name}",
        model.model_id,
        variant.unwrap_or(crate::tr!("Modellstandard"))
    )
}

pub(crate) fn effective_reasoning(
    app: &App,
    project: ProjectId,
    role: &str,
    preference: &Reasoning,
) -> Reasoning {
    let inherited = Reasoning::Inherit;
    let factory = app.models.factory.value.as_ref();
    let project = app
        .models
        .projects
        .get(&project)
        .and_then(|cached| cached.value.as_ref());
    preference
        .resolve(
            project
                .and_then(|project| project.reasoning.get(role))
                .unwrap_or(&inherited),
        )
        .resolve(
            factory
                .and_then(|factory| factory.reasoning.get(role))
                .unwrap_or(&inherited),
        )
        .resolve(
            factory
                .and_then(|factory| factory.reasoning.get("default"))
                .unwrap_or(&inherited),
        )
        .resolve(&Reasoning::ModelDefault)
        .clone()
}
