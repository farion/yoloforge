use super::*;

pub(crate) fn new_release_button(ui: &mut egui::Ui, app: &mut App) {
    let Some(project) = app.settings.project else {
        return;
    };
    let unavailable = blocked(app);
    let overview = app.releases.overviews.get(&project);
    let def = overview
        .and_then(|o| preferred(app, project, &o.runners))
        .cloned();
    let refresh_error = overview_error(app, project);
    let start_blocked = unavailable.or(refresh_error).or_else(|| match overview {
        None => Some(crate::tr!(
            "Die Release-Konfiguration liegt noch nicht vor."
        )),
        Some(o) if o.busy => busy_reason(o),
        Some(_) if def.is_none() => Some(crate::tr!(
            "Kein erreichbarer Runner meldet eine gültige Release-Konfiguration."
        )),
        Some(_) => None,
    });
    let button = design::icon_button(
        ui,
        egui_phosphor::regular::PLUS,
        crate::tr!("Neues Release"),
        start_blocked,
    );
    if let Some(definition) = def.filter(|_| button.clicked()) {
        open_new(app, project, definition);
    }
}

pub(crate) fn show(ui: &mut egui::Ui, app: &mut App) {
    let Some(project) = app.settings.project else {
        return;
    };
    if let Some(message) = overview_error(app, project) {
        ui.colored_label(RED, message);
    }
    let Some(o) = app
        .releases
        .history_pages
        .get(&project)
        .or_else(|| app.releases.overviews.get(&project))
    else {
        if allowed(app) && overview_error(app, project).is_none() {
            crate::skeleton::show(ui, crate::skeleton::Kind::Rows);
        }
        return;
    };
    if o.history.is_empty() {
        design::list_empty_state_with_hint(
            ui,
            Page::Releases.icon(),
            crate::tr!("Noch keine Releases."),
            Some(crate::tr!(
                "Bitte einen Chat, einen Release-Ablauf zu erstellen."
            )),
        );
        return;
    }
    let mut picked = None;
    let mut fix = None;
    let fix_blocked = blocked(app)
        .or_else(|| {
            app.snapshot
                .as_ref()
                .and_then(|s| crate::directs::create_blocked(app, s))
        })
        .or(design::pending(
            app.releases
                .pending
                .values()
                .any(|op| matches!(op, Operation::FixChat(..))),
        ));
    let next = o.next_before;
    let historical = app.releases.history_pages.contains_key(&project);
    let (latest, older) = egui::ScrollArea::vertical()
        .id_salt(("release-list", project))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for release in &o.history {
                let title = release_title(release);
                let (status, color) = pill(release.status, release.cancel_requested);
                let card = ui
                    .push_id(release.id, |ui| {
                        design::intent_list_card(ui, color.gamma_multiply(0.8), true, |ui| {
                            design::intent_list_header(
                                ui,
                                title,
                                None,
                                (release.status == Status::Failed)
                                    .then_some(design::ICON_BUTTON_SIZE),
                                |ui, width| {
                                    design::IntentCardPill::status(
                                        ui, "", status, color, None, width,
                                    )
                                },
                                |ui| {
                                    if design::icon_button(
                                        ui,
                                        egui_phosphor::regular::ROBOT,
                                        crate::tr!("Release im Chat reparieren"),
                                        fix_blocked,
                                    )
                                    .clicked()
                                    {
                                        fix = Some(release.id);
                                    }
                                },
                            );
                            design::intent_list_metadata(ui, timestamp(release.started_unix_ms));
                            if let Some(duration) = duration_label(release) {
                                design::intent_list_metadata(ui, duration);
                            }
                        })
                    })
                    .inner;
                if card.clicked() && fix.is_none() {
                    picked = Some(release.id);
                }
            }
            let latest = historical && ui.link(crate::tr!("Neueste Releases")).clicked();
            let older = next.filter(|_| ui.link(crate::tr!("Ältere Releases")).clicked());
            (latest, older)
        })
        .inner;
    if latest {
        app.releases.history_pages.remove(&project);
        app.releases.history_cursors.remove(&project);
        request(
            app,
            Operation::Overview(project),
            "GET",
            start_path(project),
            Value::Null,
        );
    }
    if let Some(before) = older {
        app.releases.history_cursors.insert(project, before);
        request(
            app,
            Operation::History(project, before),
            "GET",
            format!("{}?before={before}", start_path(project)),
            Value::Null,
        );
    }
    if let Some(id) = picked {
        app.releases.output = Some((project, id));
        app.releases.next = None;
    }
    if let Some(id) = fix {
        fix_chat(app, project, id);
    }
}
