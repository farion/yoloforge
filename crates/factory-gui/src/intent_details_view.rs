//! Intent details are shared by the legacy overview and the chronological view.
use crate::{
    app::{App, AMBER, GREEN, MUTED, RED},
    conversation, design,
    model::*,
};
use factory_core::*;
use factory_protocol::Snapshot;

pub(crate) fn context_read(ui: &mut egui::Ui, app: &mut App, id: TicketId) {
    if app.intent_integration_pending.contains(&id)
        && app
            .intent_integrations
            .get(&id)
            .is_none_or(|value| value.timeline.is_none())
    {
        crate::skeleton::tail(ui, crate::skeleton::Kind::History);
    }
    if let Some(error) = app.intent_context_errors.get(&id).cloned() {
        conversation::factory_error(ui, &error);
        if design::button(
            ui,
            egui::Button::new(crate::tr!("Erneut versuchen")),
            design::offline(app.online),
        )
        .clicked()
            && app.intent_context_pending.insert(id)
        {
            app.intent_context_errors.remove(&id);
            app.backend.intent_context(id, None);
        }
    } else if app.online
        && !app.indexed_contexts.contains(&id)
        && app.intent_context_pending.contains(&id)
    {
        crate::skeleton::tail(ui, crate::skeleton::Kind::History);
    }
}

pub(crate) fn problems(ui: &mut egui::Ui, app: &mut App, snapshot: &Snapshot, ticket: &Ticket) {
    context_read(ui, app, ticket.id);
    let problems = active_intent_problems(snapshot, ticket.project_id)
        .filter(|(_, owner)| owner.id == ticket.id)
        .collect::<Vec<_>>();
    if ticket.status.allows_runner_reassignment(
        ticket.execution_command.is_some(),
        ticket.requested_session.is_some(),
    ) && snapshot.editable_tasks.contains_key(&ticket.id)
    {
        if design::button(
            ui,
            egui::Button::new(crate::tr!("Runner wechseln")),
            design::offline(app.online),
        )
        .clicked()
        {
            app.edit_task(ticket.id);
        }
    }
    if intent_has_blocker(ticket)
        && !problems
            .iter()
            .any(|(problem, _)| !problem.reason.trim().is_empty())
    {
        let detail=intent_blocker_detail(snapshot,ticket).or_else(||
            (ticket.status!=TicketState::RecoveryQueued
                && !snapshot.questions.iter().any(|q|intent_clarification(q,ticket))
                && !app.intent_context_pending.contains(&ticket.id)).then_some(crate::tr!(
                "Die Factory meldet eine Blockade ohne Fehlerdetails. Prüfe den Verlauf der Factory-Phasen dieses Intents.")));
        if let Some(detail) = detail {
            conversation::factory_error(ui, detail);
        }
    }
    if !problems.is_empty() {
        app.intent_problems(ui, snapshot, problems);
        let line_height = conversation::line_height(ui);
        ui.add_space(line_height);
    }
}

pub(crate) fn load_settings(app: &mut App, index: usize, ticket: &Ticket) {
    let mut settings = std::mem::take(&mut app.tabs[index].intent_settings);
    let path = format!("/v1/tasks/{}/settings", ticket.id);
    settings.settle(app);
    if app.online
        && !settings.is_pending()
        && settings.error.is_none()
        && settings
            .value
            .as_ref()
            .and_then(Option::as_ref)
            .is_some_and(|s| s.revision.0 < ticket.revision.0)
    {
        settings.fetch(app, &path);
    }
    settings.load(app, &path);
    app.tabs[index].intent_settings = settings;
}

pub(crate) fn settings(ui: &mut egui::Ui, app: &mut App, index: usize, ticket: &Ticket) {
    load_settings(app, index, ticket);
    let path = format!("/v1/tasks/{}/settings", ticket.id);
    let mut settings = std::mem::take(&mut app.tabs[index].intent_settings);
    conversation::transcript_text(ui, |ui| {
        ui.strong(crate::tr!("Settings"));
        let line_height = conversation::line_height(ui);
        ui.add_space(line_height);
        let snapshot = app.snapshot.as_deref();
        let runner = snapshot
            .and_then(|s| crate::runner_status::Offline::intent(s, ticket).name())
            .or_else(|| {
                ticket.requested_runner.map(|id| {
                    snapshot
                        .and_then(|s| s.runners.iter().find(|runner| runner.id == id))
                        .map(|runner| runner.name.clone())
                        .unwrap_or_else(|| id.to_string())
                })
            })
            .unwrap_or_else(|| crate::tr!("Auto Runner").into());
        ui.label(format!("Runner: {runner}"));
        if let Some(Some(value)) = &settings.value {
            if !value.dependencies.is_empty() {
                ui.strong("Abhängigkeiten");
            }
            for dependency in &value.dependencies {
                let state = if dependency.integrated {
                    "Integriert"
                } else {
                    intent_status_label(dependency.status)
                };
                if ui
                    .link(format!(
                        "{} · {} · {}",
                        dependency.key, dependency.title, state
                    ))
                    .clicked()
                {
                    app.open_intent_archive_row(ticket.project_id, dependency.id);
                }
            }
            let catalog = app
                .models
                .factory
                .value
                .as_ref()
                .map_or(&[][..], |m| m.accesses.as_slice());
            let model = value
                .models
                .as_ref()
                .and_then(|models| {
                    models
                        .implementer_override
                        .as_ref()
                        .or(models.implementer.as_ref())
                })
                .map(|model| crate::model_settings::label(catalog, model));
            let model = match (
                value
                    .models
                    .as_ref()
                    .and_then(|m| m.implementer_override.as_ref()),
                model,
            ) {
                (None, Some(model)) => format!("Default ({model})"),
                (_, Some(model)) => model,
                _ => "Default".into(),
            };
            ui.label(format!("{}: {model}", crate::tr!("Modell")));
            for (label, enabled) in [
                (crate::tr!("Grill me"), value.grill_me),
                (crate::tr!("Projektwissen"), value.include_project_knowledge),
            ] {
                let (icon, color, state) = if enabled {
                    (
                        egui_phosphor::regular::CHECK_CIRCLE,
                        GREEN,
                        crate::tr!("Aktiviert"),
                    )
                } else {
                    (egui_phosphor::regular::X, MUTED, crate::tr!("Deaktiviert"))
                };
                ui.horizontal(|ui| {
                    ui.label(format!("{label}:"));
                    ui.colored_label(color, icon)
                        .on_hover_text(state)
                        .widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Label, true, state)
                        });
                });
            }
            let mcps = crate::mcp_settings::intent_names(ui, app, &value.local_mcps);
            ui.label(format!(
                "MCPs: {}",
                if mcps.is_empty() {
                    crate::tr!("Keine").into()
                } else {
                    mcps.join(", ")
                }
            ));
        } else if let Some(error) = &settings.error {
            ui.colored_label(RED, error);
            if app.online && ui.button(crate::tr!("Erneut versuchen")).clicked() {
                settings.fetch(app, &path);
            }
        } else if matches!(&settings.value, Some(None)) {
            ui.colored_label(AMBER,crate::tr!("Diese Factory stellt die übrigen Intent-Settings noch nicht bereit. Aktualisiere die Factory und lade die Settings erneut."));
            if app.online && ui.button(crate::tr!("Erneut versuchen")).clicked() {
                settings.fetch(app, &path);
            }
        } else {
            ui.colored_label(
                MUTED,
                if app.online {
                    crate::tr!("Wird geladen …")
                } else {
                    crate::tr!("Offline")
                },
            );
        }
    });
    app.tabs[index].intent_settings = settings;
}
