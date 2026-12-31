//! Local checkout list and comparison labels.
use super::*;

pub(super) fn target_label(
    phase: wire::TargetPhase,
    current: bool,
    connected: bool,
) -> &'static str {
    if !connected {
        return crate::tr!("Warte auf Sync · GUI offline");
    }
    match phase {
        wire::TargetPhase::Syncing => crate::tr!("Synchronisieren"),
        wire::TargetPhase::LocalChanges => crate::tr!("Lokale Änderungen vorhanden"),
        wire::TargetPhase::Unavailable => crate::tr!("Warte auf Sync · Kopie nicht verfügbar"),
        wire::TargetPhase::Current if current => crate::tr!("Synchron"),
        wire::TargetPhase::Current => {
            crate::tr!("Die GUI hat den neuen Factory-Stand noch nicht bestätigt.")
        }
        wire::TargetPhase::Waiting => crate::tr!("Warte auf Git-Rückmeldung der GUI."),
    }
}

pub(super) fn local_targets(app: &App, project: ProjectId) -> Vec<wire::LocalTarget> {
    let own = app.settings.local_copies.iter().find(|c| {
        c.server.trim_end_matches('/') == app.server.trim_end_matches('/') && c.project == project
    });
    let mut targets = current_view(app, project)
        .and_then(|view| view.copies.as_ref())
        .or_else(|| {
            app.sync_details.targets.as_ref().filter(|_| {
                app.sync_details.project == Some(project)
                    && app.sync_details.generation == app.backend.generation
                    && app.sync_details.boot
                        == app.snapshot.as_ref().map(|snapshot| snapshot.boot_id)
            })
        })
        .map(|p| p.entries.clone())
        .unwrap_or_default();
    if let (Some(copy), Some(desktop)) = (&own, app.backend.desktop_id) {
        let report = app
            .local_copy_status
            .get(&project)
            .filter(|report| report.path == copy.path);
        let registered = targets
            .iter()
            .find(|target| target.desktop == desktop && target.path == copy.path);
        let seen_ms = registered.map_or(0, |target| target.seen_ms);
        let error = registered.and_then(|t| t.error.clone());
        let name = registered
            .map(|t| t.name.clone())
            .or_else(|| report.map(|r| r.name.clone()))
            .unwrap_or_else(|| crate::tr!("Dieses Gerät").into());
        targets.retain(|t| t.desktop != desktop);
        targets.push(wire::LocalTarget {
            error,
            connected: Some(app.online),
            auto_submit_at_ms: report.and_then(|r| r.auto_submit_at_ms),
            desktop,
            name,
            path: copy.path.clone(),
            commit: report.and_then(|r| r.commit.clone()),
            phase: report.map_or(wire::TargetPhase::Waiting, |r| r.phase),
            seen_ms,
            operating_system: Some(factory_protocol::client_operating_system().into()),
        });
    }
    targets.sort_by_cached_key(|t| {
        (
            t.name.to_lowercase().encode_utf16().collect::<Vec<_>>(),
            t.desktop,
        )
    });
    targets
}

pub(super) fn confirmation_progress(
    app: &App,
    project: ProjectId,
    state: &wire::State,
    rows: &[Row],
) -> Option<String> {
    let head = state
        .head
        .as_ref()
        .filter(|_| app.online && state.conflict.is_empty())?;
    let view = current_view(app, project);
    let copies = local_targets(app, project);
    let total = copies.len() + rows.len();
    let confirmed = copies
        .iter()
        .filter(|t| {
            t.phase == wire::TargetPhase::Current
                && t.commit.as_ref() == Some(head)
                && target_connected(app, t)
        })
        .count()
        + rows
            .iter()
            .filter(|row| {
                row.status == Status::Current
                    && view
                        .and_then(|v| v.runner_checkouts.iter().find(|c| c.runner == row.id))
                        .map_or(row.applied.as_ref() == Some(head), |c| {
                            c.report.commit.as_ref() == Some(head)
                        })
            })
            .count();
    (total > 0 && confirmed < total).then(|| {
        crate::tr!(
            "Factory-Stand bestätigt: {} von {} Zielen",
            confirmed,
            total
        )
    })
}

pub(super) fn target_connected(app: &App, target: &wire::LocalTarget) -> bool {
    app.online
        && if app.backend.desktop_id == Some(target.desktop) {
            true
        } else if let Some(desktops) = app
            .header_presence
            .as_ref()
            .and_then(|presence| presence.connected_desktops.as_ref())
        {
            desktops.contains(&target.desktop)
        } else {
            target.connected.unwrap_or_else(|| {
                crate::overview::now_ms().saturating_sub(target.seen_ms)
                    <= wire::LOCAL_TARGET_FRESHNESS_MS
            })
        }
}

pub(super) fn target_status(
    target: &wire::LocalTarget,
    state: &wire::State,
    connected: bool,
) -> Status {
    if !connected {
        return Status::Offline;
    }
    match target.phase {
        wire::TargetPhase::Syncing => Status::Syncing,
        wire::TargetPhase::Waiting => Status::CheckoutWaiting,
        wire::TargetPhase::LocalChanges if target.auto_submit_at_ms.is_some() => Status::AutoSubmit,
        wire::TargetPhase::LocalChanges => Status::LocalChanges,
        wire::TargetPhase::Unavailable => Status::Retrying,
        wire::TargetPhase::Current if target.commit.is_some() && target.commit == state.head => {
            Status::Current
        }
        wire::TargetPhase::Current => Status::LocalBehind,
    }
}

pub(super) fn show_local_targets(
    ui: &mut egui::Ui,
    app: &mut App,
    project: ProjectId,
    state: &wire::State,
) {
    let own = app
        .settings
        .local_copies
        .iter()
        .find(|c| {
            c.server.trim_end_matches('/') == app.server.trim_end_matches('/')
                && c.project == project
        })
        .cloned();
    let targets = local_targets(app, project);
    let page = current_view(app, project)
        .and_then(|view| view.copies.as_ref())
        .or(app.sync_details.targets.as_ref());
    let comparison = page.and_then(|page| page.comparison.clone());
    let loaded = page.is_some();
    if let Some(error) = &app.sync_details.targets_error {
        show_read_error(
            ui,
            app.online,
            crate::tr!("Lokale Kopien konnten nicht geladen werden."),
            error,
        );
    } else if !loaded && app.online && targets.is_empty() {
        crate::skeleton::show(ui, crate::skeleton::Kind::Rows);
    } else if targets.is_empty() && !loaded {
        ui.label(Status::Offline.label());
    } else if targets.is_empty() && loaded && app.sync_details.target_after.is_none() {
        ui.label(crate::tr!("Im Projektmenü eine lokale Kopie einrichten."));
    }
    for target in targets {
        ui.push_id(target.desktop,|ui| {
            let current=target.commit.is_some() && target.commit==state.head;
            let connected=target_connected(app,&target);
            let status = target_status(&target, state, connected);
            let color = status.color();
            let working = connected && target.phase == wire::TargetPhase::Syncing;
            let os = target.operating_system.as_deref().unwrap_or(crate::tr!("OS nicht gemeldet"));
            let title = format!("{} ({os})", target.name);
            let distance = distance_label(state, target.commit.as_deref(), comparison.as_ref());
            let response = design::sync_status_tile(ui, design::SyncTile {
                title: &title, subtitle: Some(&target.path), status: target_label(target.phase, current, connected),
                icon: status.icon(), color, working,
                clickable: true, commit: target.commit.as_deref(), distance: Some(&distance),
            }, |ui| {
            if connected && target.phase == wire::TargetPhase::LocalChanges {
                if let Some(due) = target.auto_submit_at_ms {
                    ui.colored_label(color, local_countdown(due, crate::overview::now_ms()));
                    ui.ctx().request_repaint_after(Duration::from_secs(1));
                }
            }
            if status != Status::Current && status != Status::LocalChanges {
                let reason = if connected && target.phase == wire::TargetPhase::Waiting && state.head.is_none() {
                    crate::tr!("Wartet auf den ersten Factory-Referenzstand.")
                } else if connected && target.phase == wire::TargetPhase::Waiting && target.commit.is_some() {
                    crate::tr!("Warte auf Bestätigung des Commits durch die Factory.")
                } else if connected && target.phase == wire::TargetPhase::Unavailable {
                    target.error.as_deref().unwrap_or_else(||target_label(target.phase,current,connected))
                } else { target_label(target.phase,current,connected) };
                ui.label(RichText::new(reason)
                    .size(design::LIST_CARD_DETAIL_SIZE).color(color));
                if target.seen_ms > 0 && connected {
                    ui.label(RichText::new(crate::tr!("Letzte Git-Meldung: {}",crate::model::timestamp(target.seen_ms)))
                        .size(design::LIST_CARD_DETAIL_SIZE).color(MUTED));
                }
            }
            if app.backend.desktop_id==Some(target.desktop) {
                #[cfg(test)]
                ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("test-submit-local-copy"),(egui::Rect::NOTHING,false)));
                if own.as_ref().filter(|_| !current || target.phase != wire::TargetPhase::Current).is_some() {
                    if target.phase==wire::TargetPhase::Unavailable {
                        ui.label(RichText::new(crate::tr!("Pfad, Dateirechte und laufende Git-Vorgänge prüfen; der Abgleich wird automatisch erneut versucht.")).size(design::LIST_CARD_DETAIL_SIZE));
                        if design::action_link(ui, crate::tr!("Lokale Kopie"), None).is_some_and(|link| link.clicked()) {
                            app.dialog = Some(crate::dialogs::Dialog::local_copy(project));
                        }
                    }
                    if target.phase==wire::TargetPhase::LocalChanges {
                        let blocker=design::pending(app.sync_details.writing)
                            .or((state.head.is_none() || !state.conflict.is_empty()).then_some(crate::tr!("Zuerst den Factory-Stand in Synchronisation klären.")));
                        let label = if target.auto_submit_at_ms.is_some() { crate::tr!("Jetzt direkt übernehmen") }
                            else { crate::tr!("Lokale Änderungen einreichen") };
                        let submit=design::action_link(ui,label,blocker);
                        #[cfg(test)]
                        ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new("test-submit-local-copy"),
                            submit.as_ref().map_or((egui::Rect::NOTHING,false), |link| (link.rect,link.enabled()))));
                        if submit.is_some_and(|link| link.clicked()) {
                            app.backend.take_over_local(project, target.path.clone(), target.desktop);
                        }
                    }
                }
            } else if target.phase==wire::TargetPhase::LocalChanges {
                ui.label(RichText::new(crate::tr!("Die zugehörige GUI reicht lokale Änderungen automatisch bei der Factory ein.")).size(design::LIST_CARD_DETAIL_SIZE));
            }
            });
            if response.clicked() {
                if app.backend.desktop_id == Some(target.desktop) && own.is_some() {
                    app.dialog = Some(crate::dialogs::Dialog::local_copy(project));
                } else {
                    app.dialog = Some(crate::dialogs::Dialog::form(crate::tr!("Lokale Kopie"),
                        &crate::tr!("{name} ({os})\n{path}\n\nEntfernt nur die Registrierung dieser lokalen Kopie aus diesem Projekt. Dateien bleiben erhalten. Eine aktive GUI kann die Kopie erneut registrieren.",
                            name=target.name, os=os, path=target.path),
                        "DELETE", format!("/v1/projects/{project}/local-targets/{}", target.desktop),
                        serde_json::json!({"request_id": RequestId::new()})));
                }
            }
        });
    }
    if current_view(app, project).is_some_and(|view| view.copies.is_some()) {
        return;
    }
    let next = app
        .sync_details
        .targets
        .as_ref()
        .and_then(|p| p.next.clone());
    if app.sync_details.target_after.is_none() && next.is_none() {
        return;
    }
    let pagination_blocker =
        design::offline(app.online).or(design::pending(app.sync_details.pending()));
    ui.horizontal_wrapped(|ui| {
        if app.sync_details.target_after.is_some()
            && design::action_link(ui, crate::tr!("Erste lokale Kopien"), pagination_blocker)
                .is_some_and(|link| link.clicked())
        {
            app.sync_details.target_after = None;
            app.sync_details.targets = None;
            app.sync_details.refresh = true;
            ui.ctx().request_repaint();
        }
        if let Some(next) = next {
            if design::action_link(ui, crate::tr!("Weitere lokale Kopien"), pagination_blocker)
                .is_some_and(|link| link.clicked())
            {
                app.sync_details.target_after = Some(next);
                app.sync_details.targets = None;
                app.sync_details.refresh = true;
                ui.ctx().request_repaint();
            }
        }
    });
}

pub(super) fn local_countdown(due: u64, now: u64) -> String {
    let seconds = due.saturating_sub(now).div_ceil(1000);
    crate::tr!("Lokale Änderungen – automatische Übernahme in {}, sofern keine weiteren Änderungen erfolgen.",
        format!("{}:{:02}", seconds / 60, seconds % 60))
}

pub(super) fn distance_label(
    state: &wire::State,
    commit: Option<&str>,
    comparison: Option<&wire::CommitComparison>,
) -> String {
    let Some(commit) = commit else {
        return crate::tr!("Kein Stand zum Vergleichen").into();
    };
    let Some(head) = state.head.as_deref().filter(|_| state.conflict.is_empty()) else {
        return crate::tr!("Kein Factory-Referenzstand").into();
    };
    if commit == head {
        return crate::tr!("Aktuell").into();
    }
    match comparison
        .filter(|c| c.head == head)
        .and_then(|c| c.distances.get(commit))
    {
        Some(wire::CommitDistance {
            ahead: 0,
            behind: 1,
        }) => crate::tr!("1 Commit zurück").into(),
        Some(wire::CommitDistance { ahead: 0, behind }) => {
            crate::tr!("{count} Commits zurück", count = behind)
        }
        Some(wire::CommitDistance { ahead, behind: 0 }) => {
            crate::tr!("Voraus: {count}", count = ahead)
        }
        Some(wire::CommitDistance { ahead, behind }) => crate::tr!(
            "Abgezweigt: +{ahead} / −{behind}",
            ahead = ahead,
            behind = behind
        ),
        None => match comparison
            .filter(|c| c.head == head)
            .and_then(|c| c.observations.get(commit))
        {
            Some(wire::ObservationStatus::Failed) => comparison
                .and_then(|c| c.errors.get(commit))
                .cloned()
                .unwrap_or_else(|| crate::tr!("Git-Abstandsberechnung fehlgeschlagen").into()),
            Some(wire::ObservationStatus::Running) => crate::tr!("Berechne Git-Abstand").into(),
            _ => crate::tr!("Kein Git-Abstand vorhanden").into(),
        },
    }
}
