use super::*;

pub(super) fn shell_argument(argument: &str) -> String {
    if !argument.is_empty()
        && argument
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/._-=:".contains(&c))
    {
        argument.into()
    } else {
        format!("'{}'", argument.replace('\'', "'\\''"))
    }
}

pub(crate) fn timeline_steps(tab: &crate::app::SessionTab) -> Vec<TimelineStep> {
    tab.merger_git
        .iter()
        .cloned()
        .map(TimelineStep::Git)
        .chain(validation_steps(tab.merger_validations.iter().cloned()))
        .chain(
            tab.merger_events
                .iter()
                .cloned()
                .map(TimelineStep::Integration),
        )
        .chain(
            tab.merger_handoffs
                .iter()
                .cloned()
                .map(TimelineStep::Handoff),
        )
        .collect()
}

pub(super) fn row_owner(
    row: &crate::conversation::TranscriptRow,
    tasks: &[factory_protocol::project_sync::MergerTask],
) -> String {
    use crate::conversation::TranscriptRow::*;
    let integration = match row {
        Factory(TimelineStep::Git(g)) => g.integration,
        Factory(TimelineStep::Integration(e)) => Some(e.integration),
        Factory(TimelineStep::Validation(v) | TimelineStep::ValidationHandoff(v)) => {
            Some(v.integration)
        }
        Factory(TimelineStep::Handoff(h)) => h.integration,
        Factory(TimelineStep::Progress(p)) => Some(p.integration),
        Message(command, _) => tasks
            .iter()
            .find(|t| t.commands.contains(command))
            .map(|t| t.integration),
        Question(q) => tasks
            .iter()
            .find(|t| t.commands.contains(&q.command_id))
            .map(|t| t.integration),
        _ => None,
    };
    if let Some(id) = integration {
        return format!("integration/{id}");
    }
    if let Factory(TimelineStep::Git(git)) = row {
        if let Some(batch) = git.batch {
            return format!("git-batch/{batch}");
        }
    }
    match row {
        Message(command, _) => format!("command/{command}"),
        Question(q) => format!("command/{}", q.command_id),
        Factory(TimelineStep::Git(_)) => "sync/legacy".into(),
        Factory(step) => format!("step/{:?}", step.key()),
    }
}

pub(super) fn retain_task_order(order: &mut Vec<String>, incoming: impl Iterator<Item = String>) {
    for key in incoming {
        if !order.contains(&key) {
            order.push(key);
        }
    }
}

pub(super) fn task_title(task: &factory_protocol::project_sync::MergerTask) -> String {
    if matches!(
        task.progress.validation_state.as_deref(),
        Some("queued" | "running")
    ) {
        return validation_task_title(task.intent_key.as_deref(), task.integration);
    }
    if task.source.starts_with("release/") {
        return format!(
            "{} · #{}",
            crate::tr!("Release-Ergebnis integrieren"),
            task.integration
        );
    }
    if task.title.is_some() || task.intent_key.is_some() {
        return crate::tr!(
            "{} „{}“ integrieren",
            task.intent_key.as_deref().unwrap_or("Intent"),
            task.title.as_deref().unwrap_or("")
        );
    }
    let name = task.source_name.as_deref().unwrap_or_else(|| {
        task.source
            .split_once('/')
            .map(|(_, id)| id)
            .unwrap_or(&task.source)
    });
    if task.source.starts_with("desktop/")
        || task.source.starts_with("personal/")
        || task.source.starts_with("merger/")
    {
        let action = if task.progress.status == IntegrationStatus::Conflict {
            crate::tr!("Sync reparieren")
        } else {
            crate::tr!("Sync durchführen")
        };
        format!("{action} · {name} · #{}", task.integration)
    } else {
        crate::tr!("Intents integrieren").into()
    }
}

pub(super) fn validation_task_title(intent_key: Option<&str>, integration: u64) -> String {
    match intent_key {
        Some(key) => crate::tr!("{} für die Integration validieren", key),
        None => crate::tr!("Integration #{} validieren", integration),
    }
}

pub(super) fn fallback_task_title(
    key: &str,
    rows: &[crate::conversation::TranscriptRow],
) -> String {
    use crate::conversation::TranscriptRow;
    if let Some(run) = rows.iter().find_map(|row| match row {
        TranscriptRow::Factory(
            TimelineStep::Validation(run) | TimelineStep::ValidationHandoff(run),
        ) => Some(run),
        _ => None,
    }) {
        return validation_task_title(None, run.integration);
    }
    if key == "workspace"
        || matches!(
            rows.first(),
            Some(TranscriptRow::Factory(TimelineStep::Git(_)))
        )
    {
        return crate::tr!("Sync durchführen").into();
    }
    if let Some(integration) = key.strip_prefix("integration/") {
        return crate::tr!("Integration #{} verarbeiten", integration);
    }
    crate::tr!("Integrator-Auftrag").into()
}

pub(super) fn repairing_validation(
    progress: &MergerIntegrationProgress,
    rows: &[crate::conversation::TranscriptRow],
) -> bool {
    progress.status == IntegrationStatus::Conflict
        && rows
            .iter()
            .filter_map(|row| match row {
                crate::conversation::TranscriptRow::Factory(TimelineStep::Validation(run)) => {
                    Some(run)
                }
                _ => None,
            })
            .max_by_key(|run| run.queued_ms.unwrap_or(run.started_ms))
            .is_some_and(|run| matches!(run.state.as_str(), "failed" | "script_error"))
}

pub(super) fn progress_task_status(
    progress: &MergerIntegrationProgress,
) -> crate::conversation::TaskStatus {
    use crate::conversation::TaskStatus;
    if progress.status == IntegrationStatus::Integrated {
        TaskStatus::Succeeded
    } else if progress.blocker.is_some() {
        TaskStatus::Failed
    } else if progress.working {
        TaskStatus::Running
    } else {
        TaskStatus::Waiting
    }
}

/// One expandable parent per durable job. Status updates never become new parents.

pub(crate) fn show_tasks(
    ui: &mut egui::Ui,
    app: &mut App,
    index: usize,
    rows: &[crate::conversation::TranscriptRow],
) -> bool {
    use crate::conversation::{self, TranscriptRow};
    if app.tabs[index].intent.is_some() {
        return show_intent_timeline(ui, app, index, rows);
    }
    let tab = &app.tabs[index];
    let tasks = tab.merger_tasks.clone();
    let project = tab.project;
    let intent = tab.intent;
    let mut groups = std::collections::BTreeMap::<String, Vec<TranscriptRow>>::new();
    let mut incoming = Vec::new();
    for task in &tasks {
        let key = format!("integration/{}", task.integration);
        incoming.push(key.clone());
        groups.entry(key).or_default();
    }
    for row in rows {
        let key = row_owner(row, &tasks);
        incoming.push(key.clone());
        groups.entry(key).or_default().push(row.clone());
    }
    let preparing = tab.merger_preparing || tab.merger_blocker.is_some();
    if preparing {
        incoming.push("workspace".into());
        groups.entry("workspace".into()).or_default();
    }
    let order_id = intent.map_or_else(
        || egui::Id::new(("integrator-task-order", project)),
        |intent| egui::Id::new(("integrator-task-order", project, intent)),
    );
    let mut order = ui
        .data(|d| d.get_temp::<Vec<String>>(order_id))
        .unwrap_or_default();
    for task in &tasks {
        for command in &task.commands {
            for key in &mut order {
                if *key == format!("command/{command}") {
                    *key = format!("integration/{}", task.integration);
                }
            }
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    order.retain(|key| seen.insert(key.clone()));
    retain_task_order(&mut order, incoming.into_iter());
    ui.data_mut(|d| d.insert_temp(order_id, order.clone()));
    let mut toggled = false;
    for key in order {
        let Some(children) = groups.remove(&key) else {
            continue;
        };
        let task = tasks
            .iter()
            .find(|t| key == format!("integration/{}", t.integration));
        let title = task
            .map(task_title)
            .unwrap_or_else(|| fallback_task_title(&key, &children));
        let command = children.iter().find_map(|r| {
            if let TranscriptRow::Message(id, _) = r {
                app.snapshot.as_ref()?.commands.iter().find(|c| c.id == *id)
            } else {
                None
            }
        });
        let complete = task
            .map(|t| t.progress.status == IntegrationStatus::Integrated)
            .unwrap_or_else(|| {
                command
                    .map(|c| {
                        matches!(
                            c.state,
                            factory_core::CommandState::Succeeded
                                | factory_core::CommandState::Failed
                        )
                    })
                    .unwrap_or(
                        !children.is_empty()
                            && children.iter().all(
                                |r| matches!(r,TranscriptRow::Factory(step) if step.completion().0),
                            ),
                    )
            });
        let fallback_status = command
            .map(|c| intent_step_command_label(c.state, false).to_owned())
            .unwrap_or_else(|| {
                if let Some(TranscriptRow::Factory(TimelineStep::Git(git))) = children.first() {
                    if git.batch.is_some() {
                        return if git.batch_failed {
                            crate::tr!("Git-Aufrufe beendet · nicht alle mit Exit 0").into()
                        } else {
                            crate::tr!("Git-Aufrufe mit Exit 0 abgeschlossen").into()
                        };
                    }
                    return match (git.spawn_failed, git.exit_code) {
                        (true, _) => crate::tr!("Git konnte nicht gestartet werden.").into(),
                        (_, Some(0)) => crate::tr!("Erfolgreich").into(),
                        (_, Some(code)) => format!("Exit {code}"),
                        _ => crate::tr!("Durch Signal beendet").into(),
                    };
                }
                if preparing {
                    app.tabs[index]
                        .merger_blocker
                        .as_deref()
                        .map(blocker_label)
                        .unwrap_or(crate::tr!("Integrator wird vorbereitet."))
                        .into()
                } else {
                    crate::tr!("Schritte abgeschlossen").into()
                }
            });
        let repairing = task.is_some_and(|t| repairing_validation(&t.progress, &children));
        let status = task
            .map(|task| {
                task.progress
                    .blocker
                    .as_deref()
                    .map(blocker_label)
                    .unwrap_or_else(|| {
                        if repairing {
                            if task.progress.working {
                                crate::tr!("Validierungsfehler beheben")
                            } else {
                                crate::tr!("Wartet auf den Integrator")
                            }
                        } else {
                            progress_status(&task.progress)
                        }
                    })
            })
            .unwrap_or(&fallback_status);
        let failed = task.is_some_and(|t| t.progress.blocker.is_some())
            || command.is_some_and(|c| c.state == factory_core::CommandState::Failed)
            || children.iter().any(|r| {
                matches!(r,TranscriptRow::Factory(step) if step.completion().1)
                    || matches!(r,TranscriptRow::Factory(TimelineStep::Git(g)) if g.batch_failed)
            });
        use conversation::TaskStatus;
        let state = task
            .map(|t| progress_task_status(&t.progress))
            .unwrap_or_else(|| {
                if complete {
                    if failed {
                        TaskStatus::Failed
                    } else {
                        TaskStatus::Succeeded
                    }
                } else {
                    TaskStatus::Running
                }
            });
        let color = match state {
            TaskStatus::Succeeded => crate::app::GREEN,
            TaskStatus::Failed => crate::app::RED,
            TaskStatus::Waiting => crate::app::AMBER,
            TaskStatus::Running => crate::app::BLUE,
        };
        let status = if complete {
            task.and_then(|t| t.progress.commit.as_deref())
                .map(|commit| commit[..commit.len().min(12)].to_owned())
                .unwrap_or_default()
        } else {
            status.to_owned()
        };
        let status = if complete && task.is_none() {
            String::new()
        } else {
            status
        };
        let expanded_id = egui::Id::new(("integrator-task", project, &key));
        let mut expanded = ui
            .data(|d| d.get_temp::<bool>(expanded_id))
            .unwrap_or_else(|| {
                children.iter().any(
                    |r| matches!(r,TranscriptRow::Question(q) if crate::model::needs_answer(q)),
                )
            });
        let response =
            conversation::task_status_header(ui, &title, &status, color, expanded, Some(state));
        #[cfg(test)]
        ui.data_mut(|d| {
            d.insert_temp(
                egui::Id::new(("test-integrator-task", project, &key)),
                response.rect,
            )
        });
        if response.clicked() {
            expanded = !expanded;
            ui.data_mut(|d| d.insert_temp(expanded_id, expanded));
            toggled = true;
        }
        if expanded {
            ui.scope(|ui| {
                conversation::task_body(ui, true, |ui| {
                    if let Some(task) = task {
                        let id = task.integration;
                        let loaded = ui
                            .data(|d| {
                                d.get_temp::<bool>(task_cache_id(
                                    "task-git-loaded",
                                    project,
                                    id,
                                    intent,
                                ))
                            })
                            .unwrap_or(false);
                        let loading = ui
                            .data(|d| {
                                d.get_temp::<bool>(task_cache_id(
                                    "task-git-loading",
                                    project,
                                    id,
                                    intent,
                                ))
                            })
                            .unwrap_or(false);
                        let error = ui
                            .data(|d| {
                                d.get_temp::<Option<String>>(task_cache_id(
                                    "task-git-error",
                                    project,
                                    id,
                                    intent,
                                ))
                            })
                            .flatten();
                        let next = ui
                            .data(|d| {
                                d.get_temp::<Option<u64>>(task_cache_id(
                                    "task-git-next",
                                    project,
                                    id,
                                    intent,
                                ))
                            })
                            .flatten();
                        let older = next.is_some()
                            && ui.link(crate::tr!("Ältere Git-Aufrufe laden")).clicked();
                        let retry = error.as_ref().is_some_and(|error| {
                            ui.colored_label(crate::app::RED, error);
                            ui.link(crate::tr!("Erneut versuchen")).clicked()
                        });
                        if loading {
                            ui.label(crate::tr!("Git-Aufrufe werden geladen …"));
                        } else if (!loaded || older) && error.is_none() || retry {
                            ui.data_mut(|d| {
                                d.insert_temp(
                                    task_cache_id("task-git-loading", project, id, intent),
                                    true,
                                )
                            });
                            app.backend.project_merger_page(
                                project,
                                vec![],
                                if older { next } else { None },
                                Some(id),
                                intent,
                            );
                        }
                    }
                    if key == "workspace" {
                        if app.tabs[index].merger_blocker.is_some() {
                            blocker(ui, app, index);
                        } else {
                            ui.label(crate::tr!("Integrator wird vorbereitet."));
                        }
                    }
                    let mut shown = std::collections::BTreeSet::new();
                    for row in &children {
                        if let TranscriptRow::Factory(step) = row {
                            let (_, failed) = step.completion();
                            ui.scope(|ui| {
                                if failed {
                                    ui.visuals_mut().hyperlink_color = crate::app::RED;
                                }
                                toggled |= conversation::show_display_row(
                                    ui,
                                    app,
                                    &conversation::DisplayRow::Original(row),
                                    false,
                                    false,
                                );
                            });
                        } else if let TranscriptRow::Message(command, _) = row {
                            if !shown.insert(*command) {
                                continue;
                            }
                            let state = app
                                .snapshot
                                .as_ref()
                                .and_then(|s| s.commands.iter().find(|c| c.id == *command))
                                .map(|c| c.state);
                            let label = state
                                .map(|s| intent_step_command_label(s, false))
                                .unwrap_or(crate::tr!("Integrator-Auftrag ausführen"));
                            let native = children
                                .iter()
                                .filter(|r| matches!(r,TranscriptRow::Message(id,_) if id==command))
                                .cloned()
                                .collect::<Vec<_>>();
                            let id = egui::Id::new(("task-agent", command));
                            let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or_default();
                            let response = conversation::task_header(
                                ui,
                                label,
                                "OpenCode",
                                crate::app::MUTED,
                                open,
                            );
                            if response.clicked() {
                                open = !open;
                                ui.data_mut(|d| d.insert_temp(id, open));
                                toggled = true;
                            }
                            if open {
                                conversation::task_body(ui, false, |ui| {
                                    for child in conversation::display_rows_with_execution(
                                        &native,
                                        false,
                                        app.snapshot.as_deref(),
                                    ) {
                                        toggled |= conversation::show_display_row(
                                            ui, app, &child, false, false,
                                        );
                                    }
                                });
                            }
                        } else {
                            toggled |= conversation::show_display_row(
                                ui,
                                app,
                                &conversation::DisplayRow::Original(row),
                                false,
                                false,
                            );
                        }
                    }
                    if let Some(task) =
                        task.filter(|t| t.progress.status != IntegrationStatus::Integrated)
                    {
                        let retry = repairing_validation(&task.progress, &children);
                        let mut pending = Vec::new();
                        if retry {
                            pending.push(crate::tr!("Validierung wiederholen"));
                        } else if task.progress.status == IntegrationStatus::Queued {
                            pending.push(crate::tr!("Validierung ausführen"));
                        }
                        pending.push(crate::tr!("In Factory-Stand übernehmen"));
                        for label in pending {
                            ui.colored_label(crate::app::MUTED, label);
                        }
                    }
                });
            });
        }
    }
    toggled
}

/// Intent history is a single transcript, not a tree of integration jobs.

pub(super) fn show_intent_timeline(
    ui: &mut egui::Ui,
    app: &mut App,
    index: usize,
    rows: &[crate::conversation::TranscriptRow],
) -> bool {
    use crate::conversation::{self, DisplayRow, TranscriptRow};
    let tab = &app.tabs[index];
    let (project, intent) = (tab.project, tab.intent);
    let tasks = tab.merger_tasks.clone();
    for task in tasks {
        let id = task.integration;
        let error = ui
            .data(|d| {
                d.get_temp::<Option<String>>(task_cache_id("task-git-error", project, id, intent))
            })
            .flatten();
        let next = ui
            .data(|d| {
                d.get_temp::<Option<u64>>(task_cache_id("task-git-next", project, id, intent))
            })
            .flatten();
        if next.is_some() || error.is_some() {
            let loading = ui
                .data(|d| {
                    d.get_temp::<bool>(task_cache_id("task-git-loading", project, id, intent))
                })
                .unwrap_or(false);
            if let Some(error) = &error {
                ui.colored_label(crate::app::RED, error);
            }
            if !loading
                && ui
                    .link(if error.is_some() {
                        crate::tr!("Erneut versuchen")
                    } else {
                        crate::tr!("Ältere Git-Aufrufe laden")
                    })
                    .clicked()
            {
                ui.data_mut(|d| {
                    d.insert_temp(task_cache_id("task-git-loading", project, id, intent), true)
                });
                app.backend
                    .project_merger_page(project, vec![], next, Some(id), intent);
            }
        }
    }
    let mut toggled = false;
    for row in conversation::display_rows_with_execution(rows, false, app.snapshot.as_deref()) {
        if let DisplayRow::Original(TranscriptRow::Factory(step)) = &row {
            toggled |= step.show_compact(ui);
        } else {
            toggled |= conversation::show_display_row(ui, app, &row, false, false);
        }
        let height = conversation::line_height(ui);
        ui.add_space(height);
    }
    if app.tabs[index].merger_blocker.is_some() {
        blocker(ui, app, index);
    } else if app.tabs[index].merger_preparing {
        ui.label(crate::tr!("Integrator wird vorbereitet."));
    }
    toggled
}

pub(crate) fn intent_step_command_label(
    state: factory_core::CommandState,
    submission: bool,
) -> &'static str {
    use factory_core::CommandState::*;
    match (submission, state) {
        (true, Pending) => crate::tr!("Übergabe des geprüften Stands eingereiht"),
        (true, Accepted) => crate::tr!("Geprüfter Stand wird an die Factory übergeben"),
        (true, Succeeded) => crate::tr!("Übergabe des geprüften Stands abgeschlossen"),
        (true, Failed) => crate::tr!("Übergabe des geprüften Stands fehlgeschlagen"),
        (false, Pending) => crate::tr!("Integrator-Agent eingereiht"),
        (false, Accepted) => crate::tr!("Integrator-Agent läuft"),
        (false, Succeeded) => crate::tr!("Integrator-Agent hat seinen Lauf abgeschlossen"),
        (false, Failed) => crate::tr!("Integrator-Agent fehlgeschlagen"),
    }
}

pub(crate) fn intent_result(
    state: Option<factory_core::TicketState>,
    integration: Option<&factory_protocol::desktop_reads::IntentIntegration>,
) -> Option<(&'static str, egui::Color32)> {
    use crate::app::{AMBER, GREEN};
    use factory_core::TicketState::*;
    // The Intent owns acceptance; a Git command receipt or a successful validation alone cannot open it.
    match state {
        Some(TargetMainConfirmed) => Some((
            crate::tr!("In den Factory-Stand integriert und an die Abnahme übergeben."),
            GREEN,
        )),
        Some(WaitingAcceptance) => Some((crate::tr!("Ergebnis an die Abnahme übergeben."), GREEN)),
        Some(Accepted) => Some((crate::tr!("Intent abgenommen."), GREEN)),
        Some(Cancelled) => Some((crate::tr!("Intent abgebrochen."), AMBER)),
        _ => integration
            .filter(|i| {
                i.progress.status == IntegrationStatus::Integrated && i.progress.blocker.is_none()
            })
            .map(|_| {
                (
                    crate::tr!("Integration abgeschlossen: im Factory-Stand übernommen."),
                    GREEN,
                )
            }),
    }
}

pub(super) fn progress_status(progress: &MergerIntegrationProgress) -> &'static str {
    match progress.status {
        IntegrationStatus::Integrated => crate::tr!("Im Factory-Stand übernommen"),
        IntegrationStatus::Queued if progress.working => {
            crate::tr!("Factory führt den Git Merge aus")
        }
        IntegrationStatus::Queued => crate::tr!("Wartet auf Git Merge"),
        IntegrationStatus::Conflict if progress.working => {
            crate::tr!("Factory arbeitet am Git-Konflikt")
        }
        IntegrationStatus::Conflict => crate::tr!("Wartet auf Bearbeitung des Git-Konflikts"),
        IntegrationStatus::Proposed => match progress.validation_state.as_deref() {
            Some("running") => crate::tr!("Validierung läuft"),
            Some("queued") => crate::tr!("Validierung wartet auf geeigneten Projekt-Runner"),
            Some("succeeded") => {
                crate::tr!("Validiert · wartet auf Übernahme in den Factory-Stand")
            }
            Some("failed" | "script_error") => crate::tr!("Validierung fehlgeschlagen"),
            Some("interrupted") => crate::tr!("Validierung unterbrochen · wartet auf Wiederholung"),
            _ if progress.working => crate::tr!("Validierung läuft"),
            _ => crate::tr!("Integrationskandidat wartet auf erfolgreiche Validierung"),
        },
    }
}

pub(crate) fn validation_steps(
    runs: impl Iterator<Item = std::sync::Arc<factory_protocol::project_checks::Run>>,
) -> impl Iterator<Item = TimelineStep> {
    runs.flat_map(|run| {
        let handoff = (matches!(run.state.as_str(), "failed" | "script_error")
            && run.finished_ms.is_some()
            && matches!(
                run.next_action.as_str(),
                "repair_product" | "repair_scripts" | "repair_integration"
            ))
        .then(|| TimelineStep::ValidationHandoff(run.clone()));
        std::iter::once(TimelineStep::Validation(run)).chain(handoff)
    })
}

pub(crate) fn page_controls(ui: &mut egui::Ui, app: &mut App, index: usize) {
    let tab = &app.tabs[index];
    if let Some(error) = &tab.merger_read_error {
        ui.colored_label(
            crate::app::AMBER,
            crate::tr!("Projekt-Merger konnte nicht geladen werden: {}", error),
        );
    }
    let project = tab.project;
    let (older, newest) = (tab.merger_git_next, tab.merger_git_before.is_some());
    let task_older = tab.merger_tasks_next;
    let task_newest = tab.merger_tasks_before.is_some();
    if older.is_none() && !newest && task_older.is_none() && !task_newest {
        return;
    }
    let blocked = design::offline(app.online);
    let mut page = None;
    let mut tasks_page = None;
    ui.horizontal_wrapped(|ui| {
        if let Some(before) = older {
            if design::button(
                ui,
                egui::Button::new(crate::tr!("Ältere Factory-Schritte")),
                blocked,
            )
            .clicked()
            {
                page = Some(Some(before));
            }
        }
        if newest
            && design::button(
                ui,
                egui::Button::new(crate::tr!("Neueste Factory-Schritte")),
                blocked,
            )
            .clicked()
        {
            page = Some(None);
        }
        if let Some(before) = task_older {
            if design::button(
                ui,
                egui::Button::new(crate::tr!("Ältere Integrationen")),
                blocked,
            )
            .clicked()
            {
                tasks_page = Some(Some(before));
            }
        }
        if task_newest
            && design::button(
                ui,
                egui::Button::new(crate::tr!("Neueste Integrationen")),
                blocked,
            )
            .clicked()
        {
            tasks_page = Some(None);
        }
    });
    if let Some(before) = page {
        app.tabs[index].merger_git_before = before;
        app.tabs[index].merger_git_next = None;
        refresh(app, project);
    }
    if let Some(before) = tasks_page {
        app.tabs[index].merger_tasks_before = before;
        app.tabs[index].merger_tasks_next = None;
        refresh(app, project);
    }
}
