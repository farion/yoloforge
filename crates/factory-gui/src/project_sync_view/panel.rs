use super::*;

fn show_progress(ui: &mut egui::Ui, progress: Progress) {
    ui.horizontal_wrapped(|ui| {
        if progress.working() {
            ui.add(egui::Spinner::new().size(18.0).color(BLUE));
        } else {
            ui.label(RichText::new(egui_phosphor::regular::CLOCK).color(BLUE));
        }
        ui.label(RichText::new(progress.reason()).strong());
    });
    if let Progress::Runners { running, waiting } = progress {
        ui.label(crate::tr!(
            "Runner: {running} in Arbeit · {waiting} warten auf Start",
            running = running,
            waiting = waiting
        ));
    }
    ui.add_space(12.0);
}

pub(crate) fn show(ui: &mut egui::Ui, app: &mut App) {
    super::cli::show(ui, app);
    let Some((snapshot, project)) = app.snapshot.clone().zip(app.settings.project) else {
        ui.label(crate::tr!("Noch keine Sync-Daten vorhanden."));
        return;
    };
    if app.online
        && server_supports(&snapshot, wire::STATUS_CAPABILITY)
        && current_view(app, project).is_none()
    {
        if app.sync_status.scope == scope(app) && app.sync_status.failed {
            ui.colored_label(
                RED,
                crate::tr!("Sync-Status konnte nicht geladen werden. Der Abruf wird wiederholt."),
            );
        } else {
            crate::skeleton::show(ui, crate::skeleton::Kind::Cards);
        }
        return;
    }
    let details = &mut app.sync_details;
    if details.project != Some(project)
        || details.generation != app.backend.generation
        || details.boot != Some(snapshot.boot_id)
    {
        *details = Details {
            project: Some(project),
            generation: app.backend.generation,
            boot: Some(snapshot.boot_id),
            request: details.request,
            ..Default::default()
        };
    }
    let state = state(app, project).cloned();
    if let Some(state) = &state {
        if app.sync_details.head != state.head {
            app.sync_details.head.clone_from(&state.head);
            app.sync_details.refresh = true;
        }
    }
    let (integrations, targets) = detail_endpoints(&snapshot);
    let endpoints = (
        integrations,
        targets && current_view(app, project).is_none_or(|view| view.copies.is_none()),
    );
    if app.sync_details.source_cursor
        != Some(sync_cursor(
            project,
            app.navigation_counts.as_ref(),
            snapshot.event_cursor,
        ))
    {
        app.sync_details.refresh = true;
    }
    let can_read = app.online && app.backend.is_connected() && (endpoints.0 || endpoints.1);
    if can_read {
        match app.sync_details.poll_delay(Instant::now()) {
            Some(delay) if delay.is_zero() => request_details(app, project, endpoints),
            Some(delay) => ui.ctx().request_repaint_after(delay),
            None => {}
        }
    }
    let Some(state) = state else {
        ui.label(crate::tr!("Noch keine Sync-Daten vorhanden."));
        return;
    };
    let rows = rows(app, project);
    let progress = progress(app, project, &rows);
    if let Some(progress) = progress {
        show_progress(ui, progress);
    }
    design::action_scope(ui, progress.map(Progress::reason), |ui| {
        show_details(ui, app, &snapshot, project, &state, rows);
    });
}

fn sync_heading(ui: &mut egui::Ui, title: &str) {
    let response = ui.label(
        RichText::new(title)
            .size(design::SYNC_HEADING_SIZE)
            .strong(),
    );
    #[cfg(test)]
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::new(("test-sync-heading", title)), response.rect));
    let _ = response;
}

fn show_details(
    ui: &mut egui::Ui,
    app: &mut App,
    snapshot: &Snapshot,
    project: ProjectId,
    state: &wire::State,
    rows: Vec<Row>,
) {
    let common_blocker = design::offline(app.online)
        .or(
            (!server_supports(snapshot, wire::REPAIR_CAPABILITY)).then_some(crate::tr!(
                "Server für sichere Sync-Reparaturen aktualisieren."
            )),
        )
        .or(
            (state.head.is_none() && state.conflict.is_empty()).then_some(crate::tr!(
                "Noch kein gespeicherter Projektstand vorhanden."
            )),
        );
    let targets: Vec<_> = rows
        .iter()
        .filter(|r| r.connected && r.status != Status::Current && !r.pending && r.supported)
        .map(|r| r.id)
        .collect();
    let all_blocker = common_blocker
        .or((!state.conflict.is_empty())
            .then_some(crate::tr!("Zuerst einen Projektstand auswählen.")))
        .or(rows
            .iter()
            .any(|r| r.connected && r.status != Status::Current && !r.supported)
            .then_some(crate::tr!(
                "Runner für sichere Sync-Reparaturen aktualisieren."
            )))
        .or(
            (!rows.is_empty() && rows.iter().all(|r| r.status == Status::Current))
                .then_some(crate::tr!("Alle Runner sind bereits synchron.")),
        )
        .or((targets.is_empty() && state.conflict.is_empty())
            .then_some(crate::tr!("Keine weiteren Syncprobleme behebbar.")));
    if state.head.is_none()
        || !state.conflict.is_empty()
        || pending_write(app, project).is_some()
        || rows
            .iter()
            .any(|r| r.status == Status::Retrying || r.pending)
    {
        let all = design::action_link(ui, crate::tr!("Alle Syncprobleme beheben"), all_blocker);
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                egui::Id::new("test-sync-repair-all"),
                all.as_ref().map_or((egui::Rect::NOTHING, false), |link| {
                    (link.rect, link.enabled())
                }),
            )
        });
        if all.is_some_and(|link| link.clicked()) {
            request(app, project, state.revision, targets, None);
        }
    }
    if state.head.is_none() || !state.conflict.is_empty() {
        if !state.conflict.is_empty() {
            ui.colored_label(AMBER, crate::tr!("Widersprüchliche Projektstände"));
            ui.label(crate::tr!(
                "Zuerst einen Projektstand auswählen. Andere Commits bleiben gespeichert."
            ));
        } else {
            ui.label(crate::tr!("Kein Factory-Stand bestätigt. Ursprünglichen Runner verbinden und den alten Git-Pfad wieder bereitstellen oder eine bereits gespeicherte Quelle auswählen."));
        }
        let choices = if state.conflict.is_empty() {
            state
                .observed
                .values()
                .collect::<std::collections::BTreeSet<_>>()
        } else {
            state.conflict.iter().collect()
        };
        for oid in choices {
            ui.push_id(oid, |ui| {
                let source = state
                    .observed
                    .iter()
                    .filter(|(_, tip)| *tip == oid)
                    .map(|(source, _)| source.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                ui.label(format!("{} · {source}", short_commit(Some(oid))))
                    .on_hover_text(oid);
                if design::action_link(
                    ui,
                    crate::tr!("Als Factory-Stand übernehmen"),
                    design::offline(app.online).or((!server_supports(
                        snapshot,
                        wire::INTEGRATION_CAPABILITY,
                    ))
                    .then_some(crate::tr!(
                        "Server für sichere Sync-Reparaturen aktualisieren."
                    ))),
                )
                .is_some_and(|link| link.clicked())
                {
                    request(app, project, state.revision, vec![], Some(oid.clone()));
                }
            });
        }
    }
    let comparison = current_view(app, project).and_then(|view| view.comparison.clone());
    egui::ScrollArea::vertical().id_salt(("project-sync-runners", project)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = design::SYNC_ITEM_GAP;
        sync_heading(ui, crate::tr!("Factory"));
        let confirmations = confirmation_progress(app, project, state, &rows);
        show_factory_head(ui, app, snapshot, state, confirmations.as_deref());
        super::delays::unassigned(ui, app, project, &rows);
        if server_supports(snapshot, wire::TARGETS_CAPABILITY) {
            ui.add_space(design::SYNC_SECTION_GAP - design::SYNC_ITEM_GAP);
            sync_heading(ui, crate::tr!("Lokale Kopien"));
            show_local_targets(ui, app, project, state);
        }
        ui.add_space(design::SYNC_SECTION_GAP - design::SYNC_ITEM_GAP);
        sync_heading(ui, crate::tr!("Runner"));
        let checkouts=current_view(app,project).map(|view|view.runner_checkouts.clone()).unwrap_or_default();
        if rows.is_empty() {
            ui.label(crate::tr!("Noch kein Runner für dieses Projekt bekannt."));
        }
        for row in rows {
            let checkout = checkouts.iter().find(|checkout| checkout.runner == row.id);
            let ip = row.ip.map(|ip| ip.to_string());
            let address = ip.as_deref().unwrap_or(crate::tr!("IP nicht gemeldet"));
            let subtitle = checkout.map_or_else(|| address.to_owned(),
                |checkout| format!("{address} · {}", checkout.report.path));
            let submitting = checkout_write(app, project, row.id).filter(|_|row.connected).map(|write|
                (checkout_write_reason(app, write), app.in_flight.contains(&write.id)));
            let status = if submitting.is_some() { Status::Syncing } else { row.status };
            let commit = checkout.and_then(|checkout|checkout.report.commit.as_deref()).or(row.applied.as_deref());
            let distance = if row.connected {distance_label(state, commit, comparison.as_ref())} else {String::new()};
            let description = super::evidence::description(
                checkout.map_or(row.name.as_str(), |checkout| checkout.report.path.as_str()),
                checkout.map_or(if status == Status::Syncing {wire::TargetPhase::Syncing} else {wire::TargetPhase::Current},
                    |checkout| checkout.report.phase),
                commit, state.head.as_deref(), checkout.map_or(0, |checkout|checkout.seen_ms), row.connected);
            let response = ui.push_id(row.id, |ui| design::sync_status_tile(ui, design::SyncTile {
                title: &row.name, subtitle: Some(&subtitle), status: submitting.map_or(description.as_str(), |(reason, _)| reason),
                icon: if submitting.is_some_and(|(_, working)| !working) { egui_phosphor::regular::CLOCK } else { status.icon() },
                color: status.color(), working: submitting.map_or(status == Status::Syncing, |(_, working)| working), clickable: true,
                commit, distance: Some(&distance),
            }, |ui| {
                if let Some((reason, _)) = submitting {
                    ui.label(RichText::new(reason).size(design::LIST_CARD_DETAIL_SIZE));
                } else if row.connected && !super::delays::contains(current_view(app, project), &format!("personal/{}", row.id)) {
                    ui.label(RichText::new(&description).size(design::LIST_CARD_DETAIL_SIZE).color(status.color()));
                }
                super::delays::target(ui, current_view(app, project), &format!("personal/{}", row.id), row.connected);
                if let Some(checkout) = checkout.filter(|_|row.connected) {
                    if let Some(request) = checkout.request.filter(|_| submitting.is_none()
                        && !super::delays::contains(current_view(app, project), &format!("personal/{}", row.id))) {
                        ui.label(RichText::new(crate::tr!("Übernahmeauftrag {} bei der Factory gespeichert", request))
                            .size(design::LIST_CARD_DETAIL_SIZE));
                    }
                    if let Some(error) = &checkout.error {
                        ui.label(RichText::new(error).size(design::LIST_CARD_DETAIL_SIZE).color(RED));
                    }
                    if checkout.seen_ms > 0 && matches!(status, Status::CheckoutWaiting | Status::Syncing | Status::Queued) {
                        ui.label(RichText::new(crate::tr!("Letzte Git-Meldung: {}",crate::model::timestamp(checkout.seen_ms)))
                            .size(design::LIST_CARD_DETAIL_SIZE).color(MUTED));
                    }
                    if let Some(due) = checkout.report.auto_submit_at_ms.filter(|_| status == Status::AutoSubmit) {
                        ui.label(RichText::new(local_countdown(due, crate::overview::now_ms()))
                            .size(design::LIST_CARD_DETAIL_SIZE).color(status.color()));
                        ui.ctx().request_repaint_after(Duration::from_secs(1));
                    }
                    let label = if checkout.report.phase == wire::TargetPhase::Unavailable { crate::tr!("Übernahme erneut versuchen") }
                        else if checkout.report.auto_submit_at_ms.is_some() { crate::tr!("Jetzt direkt übernehmen") }
                        else { crate::tr!("Lokale Änderungen einreichen") };
                    let integrate = if submitting.is_none() && checkout_takeover_available(checkout) {
                        design::action_link(ui,label,design::offline(app.online).or(design::pending(app.sync_details.writing)))
                    } else { None };
                    #[cfg(test)]
                    ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("test-runner-checkout-integrate",checkout.runner)),
                        integrate.as_ref().map_or((egui::Rect::NOTHING,false),|link|(link.rect,link.enabled()))));
                    if integrate.is_some_and(|link|link.clicked()) {
                        app.write(label,"POST",
                            checkout_path(project, checkout.runner),
                            serde_json::json!(wire::CheckoutRequest {request_id:RequestId::new()}));
                        ui.ctx().request_discard("show checkout submission in the click frame");
                        ui.ctx().request_repaint();
                    }
                }
                if row.status == Status::Offline {
                    ui.label(RichText::new(row.status.runner_label()).size(design::LIST_CARD_DETAIL_SIZE).color(MUTED));
                    ui.label(RichText::new(crate::tr!("Warte auf Verbindung")).size(design::LIST_CARD_DETAIL_SIZE).color(MUTED));
                    if let Some(checkout) = checkout {
                        if checkout.seen_ms > 0 {
                            ui.label(RichText::new(crate::tr!("Letzte Git-Meldung: {}",crate::model::timestamp(checkout.seen_ms)))
                                .size(design::LIST_CARD_DETAIL_SIZE).color(MUTED));
                        }
                    }
                    if let Some(error) = checkout.and_then(|checkout|checkout.error.as_deref()).or(row.error.as_deref()) {
                        ui.label(RichText::new(crate::tr!("Zuletzt gemeldeter Fehler: {}", error))
                            .size(design::LIST_CARD_DETAIL_SIZE).color(MUTED));
                    }
                }
                if row.connected {
                if let Some(error) = &row.error { ui.label(RichText::new(error).size(design::LIST_CARD_DETAIL_SIZE)); }
                if row.pending && row.status != Status::Syncing {
                    ui.label(RichText::new(if !row.connected {
                        crate::tr!("Reparatur gespeichert. Der Runner führt sie nach der Wiederverbindung aus.")
                    } else if row.error.is_some() {
                        crate::tr!("Reparatur bleibt eingereiht und wird automatisch erneut versucht.")
                    } else {
                        crate::tr!("Reparatur gespeichert. Der Runner hat noch nicht begonnen.")
                    }).size(design::LIST_CARD_DETAIL_SIZE));
                }
                if row.status == Status::Retrying || row.pending {
                    let blocked = common_blocker
                        .or((!state.conflict.is_empty()).then_some(crate::tr!("Zuerst einen Projektstand auswählen.")))
                        .or((!row.supported).then_some(crate::tr!("Runner für sichere Sync-Reparaturen aktualisieren.")))
                        .or(row.pending.then_some(crate::tr!("Für diesen Runner ist bereits eine Reparatur eingereiht.")));
                    let button = design::action_link(ui, crate::tr!("Factory-Stand übernehmen"), blocked);
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-sync-repair-runner", row.id)),
                        button.as_ref().map_or((egui::Rect::NOTHING,false), |link| (link.rect,link.enabled()))));
                    if button.is_some_and(|link| link.clicked()) { request(app, project, state.revision, vec![row.id], None); }
                }
                }
            })).inner;
            if response.clicked() {
                crate::dialogs::RunnerEditor::open(app, row.id, row.name, format!("{description} · {address}"));
            }
            #[cfg(test)]
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-sync-runner-row", row.id)), response.rect));
        }
    });
}

fn short_commit(oid: Option<&str>) -> String {
    oid.map_or_else(
        || crate::tr!("Nicht bestätigt").into(),
        |oid| {
            if oid.len() > 12 {
                format!("{}…", &oid[..12])
            } else {
                oid.into()
            }
        },
    )
}
