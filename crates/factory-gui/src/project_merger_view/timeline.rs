use super::*;

impl TimelineStep {
    pub(super) fn completion(&self) -> (bool, bool) {
        match self {
            Self::Validation(v) => (
                v.finished_ms.is_some(),
                matches!(v.state.as_str(), "failed" | "script_error"),
            ),
            Self::Git(g) => (true, g.spawn_failed || g.exit_code != Some(0)),
            Self::Progress(p) => (
                p.status == IntegrationStatus::Integrated,
                p.blocker.is_some(),
            ),
            Self::Integration(e) => (
                true,
                matches!(
                    e.step,
                    MergerIntegrationStep::Conflict | MergerIntegrationStep::TargetBlocked
                ),
            ),
            _ => (true, false),
        }
    }

    pub(crate) fn order(&self) -> (u64, u8, u64) {
        match self {
            Self::Validation(run) => (run.queued_ms.unwrap_or(run.started_ms), 2, run.integration),
            Self::ValidationHandoff(run) => (
                run.finished_ms.unwrap_or(run.started_ms),
                3,
                run.integration,
            ),
            Self::Handoff(event) => (event.at_ms, 1, event.sequence),
            Self::Release(run) => (run.started_unix_ms, 2, 0),
            Self::NativeScript(_, _, time) => (*time, 2, 0),
            Self::Git(git) => (git.started_ms, 2, git.sequence),
            Self::Integration(event) => (event.at_ms, 2, event.sequence),
            // Current state is not a historical event with an invented timestamp.
            Self::Progress(progress) => (u64::MAX, 0, progress.integration),
        }
    }

    pub(crate) fn key(&self) -> (u8, String) {
        match self {
            Self::Git(value) => (0, value.sequence.to_string()),
            Self::Integration(value) => (1, value.sequence.to_string()),
            Self::Progress(value) => (2, value.integration.to_string()),
            Self::Validation(value) => (3, value.id.to_string()),
            Self::ValidationHandoff(value) => (4, value.id.to_string()),
            Self::Handoff(value) => (5, value.sequence.to_string()),
            Self::Release(value) => (6, value.id.to_string()),
            Self::NativeScript(entry, index, _) => (
                7,
                format!(
                    "{}/{}",
                    entry.message["id"]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| entry.sequence.to_string()),
                    index
                ),
            ),
        }
    }

    pub(crate) fn show(&self, ui: &mut egui::Ui) -> bool {
        self.show_mode(ui, false)
    }

    pub(super) fn show_compact(&self, ui: &mut egui::Ui) -> bool {
        self.show_mode(ui, true)
    }

    pub(super) fn show_mode(&self, ui: &mut egui::Ui, compact: bool) -> bool {
        let prefix = if compact {
            egui_phosphor::regular::FACTORY
        } else {
            "Factory"
        };
        let (title, status, details): (String, String, String) = match self {
            Self::Validation(run) => {
                if compact {
                    if ui
                        .link(format!(
                            "{prefix} · {} #{} · {}",
                            crate::tr!("Integrationsvalidierung"),
                            run.integration,
                            validation_status(&run.state)
                        ))
                        .clicked()
                    {
                        ui.data_mut(|d| d.insert_temp(script_dialog_id(), run.as_ref().clone()));
                    }
                    return false;
                }
                if crate::conversation::factory_order_block(ui, |ui| {
                    crate::conversation::activity_prefix(ui, run.state == "running", |ui| {
                        ui.link(format!(
                            "Factory · {} #{} · {}",
                            crate::tr!("Integrationsvalidierung"),
                            run.integration,
                            validation_status(&run.state)
                        ))
                    })
                })
                .inner
                .clicked()
                {
                    ui.data_mut(|d| d.insert_temp(script_dialog_id(), run.as_ref().clone()));
                }
                return false;
            }
            Self::ValidationHandoff(run) => {
                let title = if compact {
                    format!(
                        "{prefix} · #{} · {}",
                        run.integration,
                        crate::tr!("Fehlgeschlagene Validierung reparieren")
                    )
                } else {
                    format!(
                        "#{} · {}",
                        run.integration,
                        crate::tr!("Factory → Integrator: Fehlgeschlagene Validierung reparieren.")
                    )
                };
                if crate::conversation::factory_handoff_block(ui, |ui| {
                    ui.link(title)
                        .on_hover_text(crate::tr!("Prüfprotokoll öffnen"))
                })
                .inner
                .clicked()
                {
                    ui.data_mut(|d| d.insert_temp(script_dialog_id(), run.as_ref().clone()));
                }
                return false;
            }
            Self::Handoff(event) => {
                let text = handoff_label(event.reason);
                crate::conversation::factory_handoff_block(ui, |ui| {
                    ui.label(if let Some(integration) = event.integration {
                        format!("#{integration} · {text}")
                    } else {
                        text.into()
                    })
                });
                return false;
            }
            Self::Release(run) => {
                return crate::conversation::factory_order_block(ui, |ui| {
                    crate::conversation::activity_prefix(
                        ui,
                        run.status == factory_protocol::releases::Status::Running,
                        |ui| {
                            ui.link(format!(
                                "Factory · {} · {}",
                                run.display_tag().unwrap_or("Release"),
                                crate::releases::pill(run.status, run.cancel_requested).0
                            ))
                        },
                    )
                })
                .inner
                .clicked()
            }
            Self::NativeScript(entry, index, _) => {
                let Some(tool) = crate::conversation::archived_tool(entry, *index) else {
                    return false;
                };
                let Some(command) = crate::conversation::project_script_command(tool) else {
                    return false;
                };
                let state = match crate::conversation::tool_status(tool) {
                    "running" | "streaming" => validation_status("running"),
                    "pending" => crate::tr!("Noch nicht gestartet"),
                    "completed" | "success" => validation_status("succeeded"),
                    "failed" | "error" => validation_status("failed"),
                    other => other,
                };
                if crate::conversation::activity_prefix(
                    ui,
                    crate::conversation::tool_running(tool),
                    |ui| {
                        ui.link(format!(
                            "OpenCode · $ {} · {state}",
                            design::elide_first_line(command, 100)
                        ))
                    },
                )
                .clicked()
                {
                    ui.data_mut(|d| d.insert_temp(native_dialog_id(), (entry.clone(), *index)));
                }
                return false;
            }
            Self::Git(git) => {
                let action =
                    git.arguments
                        .get(if git.arguments.first().is_some_and(|s| s == "-c") {
                            6
                        } else {
                            0
                        });
                let title = match action.map(String::as_str) {
                    Some("merge" | "merge-tree" | "commit-tree") => crate::tr!("Git Merge").into(),
                    Some(action) => format!("Git {action}"),
                    None => "Git".into(),
                };
                let status = match (git.spawn_failed, git.exit_code, action.map(String::as_str)) {
                    (true, _, _) => crate::tr!("Git konnte nicht gestartet werden.").into(),
                    (_, Some(0), _) => crate::tr!("Erfolgreich").into(),
                    (_, Some(1), Some("merge-base"))
                        if git.arguments.iter().any(|a| a == "--is-ancestor") =>
                    {
                        crate::tr!("Kein Vorfahr (Exit 1)").into()
                    }
                    (_, Some(code), _) => format!("Exit {code}"),
                    _ => crate::tr!("Durch Signal beendet").into(),
                };
                let details = format!(
                    "$ git {}\n{}\n{} · {} ms",
                    git.arguments
                        .iter()
                        .map(|a| shell_argument(a))
                        .collect::<Vec<_>>()
                        .join(" "),
                    git.directory,
                    git.exit_code
                        .map_or_else(|| status.clone(), |code| format!("Exit {code}")),
                    git.finished_ms.saturating_sub(git.started_ms)
                );
                // factory_step_log paints the compact Factory icon itself.
                let title = if compact {
                    format!("{title} · {status}")
                } else {
                    format!("{prefix} · {title} · {status}")
                };
                return crate::conversation::factory_step_log(
                    ui,
                    self.key(),
                    &title,
                    &details,
                    Some(select_git_log(git.sequence, title.clone())),
                );
            }
            Self::Integration(event) => {
                use MergerIntegrationStep::*;
                let (title, status) = match event.step {
                    Handoff => (
                        if compact {
                            crate::tr!("Integrator")
                        } else {
                            crate::tr!("Projekt-Merger → Factory")
                        },
                        crate::tr!("Merge-Kandidat zur Übernahme übergeben"),
                    ),
                    FactoryMerged => (
                        crate::tr!("Git Merge"),
                        crate::tr!("Im Factory-Stand übernommen"),
                    ),
                    Conflict => (
                        if compact {
                            crate::tr!("Integrator")
                        } else {
                            crate::tr!("Factory → Projekt-Merger")
                        },
                        crate::tr!("Git-Konflikt auflösen"),
                    ),
                    TargetConfirmed | TargetBlocked => (
                        target_title(event.branch.as_deref()),
                        if matches!(event.step, TargetConfirmed) {
                            crate::tr!("Im Zielbranch bestätigt")
                        } else {
                            crate::tr!("Übernahme blockiert")
                        },
                    ),
                };
                let mut details = format!("#{} · {}", event.integration, event.commit);
                for text in [
                    event.branch.as_deref(),
                    event.directory.as_deref(),
                    event.blocker.as_deref(),
                ]
                .into_iter()
                .flatten()
                {
                    details.push('\n');
                    details.push_str(text);
                }
                (title.into(), status.into(), details)
            }
            Self::Progress(progress) => {
                let status = progress_status(progress);
                let reason = match progress.blocker.as_deref() {
                    Some("target_main") | None => progress.delivery_reason.as_deref(),
                    Some(code) => Some(blocker_label(code)),
                };
                let mut details = reason.unwrap_or(status).to_owned();
                if let Some(commit) = &progress.commit {
                    details.push_str(&format!("\nCommit: {commit}"));
                }
                (
                    format!(
                        "{} #{}",
                        crate::tr!("Aktueller Integrationsstatus"),
                        progress.integration
                    ),
                    if progress.blocker.is_some() {
                        crate::tr!("Blockiert")
                    } else {
                        status
                    }
                    .into(),
                    details,
                )
            }
        };
        crate::conversation::factory_step(
            ui,
            self.key(),
            &format!("{prefix} · {title} · {status}"),
            &details,
        )
    }
}

pub(super) fn handoff_label(
    reason: factory_protocol::project_checks::HandoffReason,
) -> &'static str {
    use factory_protocol::project_checks::HandoffReason::*;
    match reason {
        ReleaseFailed=>crate::tr!("Factory → Integrator: Fehlgeschlagenes Release untersuchen."),
        EngineerRelease=>crate::tr!("Projekt-Engineer → Factory: Release-Skript ausführen."),
        ScriptChanges=>crate::tr!("Projekt-Engineer → Factory: Skriptänderungen integrieren."),
        ScriptConflict=>crate::tr!("Projekt-Engineer → Projekt-Merger: Konflikt beim Integrieren der Skriptänderungen auflösen."),
        ValidationRetry=>crate::tr!("Projekt-Engineer → Factory: Validierung nach der Diagnose erneut ausführen."),
        ProductRepair=>crate::tr!("Projekt-Engineer → Projekt-Merger: Fehlgeschlagenen Integrationskandidaten reparieren."),
    }
}

pub(super) fn script_dialog_id() -> egui::Id {
    egui::Id::new("project-validation-output")
}

pub(super) fn native_dialog_id() -> egui::Id {
    egui::Id::new("project-native-script-output")
}

pub(super) fn select_git_log(sequence: u64, title: String) -> impl FnOnce(&egui::Ui) {
    move |ui| {
        ui.data_mut(|d| d.insert_temp(egui::Id::new("merger-git-log-selected"), (sequence, title)))
    }
}

pub(super) fn git_log_text(log: &factory_protocol::project_sync::MergerGitLog) -> String {
    let git = &log.operation;
    let result = match (git.spawn_failed, git.exit_code) {
        (true, _) => crate::tr!("Git konnte nicht gestartet werden.").into(),
        (_, Some(code)) => format!("Exit {code}"),
        _ => crate::tr!("Durch Signal beendet").into(),
    };
    let mut text = format!(
        "$ git {}\n{}\n{result} · {} ms\n",
        git.arguments
            .iter()
            .map(|arg| shell_argument(arg))
            .collect::<Vec<_>>()
            .join(" "),
        git.directory,
        git.finished_ms.saturating_sub(git.started_ms)
    );
    match (log.stdout.as_deref(), log.stderr.as_deref()) {
        (None, None) => text.push_str(&format!(
            "\n{}",
            crate::tr!("Git-Ausgabe wurde damals nicht gespeichert.")
        )),
        (Some(""), Some("")) => text.push_str(&format!("\n{}", crate::tr!("Keine Git-Ausgabe."))),
        (stdout, stderr) => {
            for (name, stream) in [("stdout", stdout), ("stderr", stderr)] {
                if let Some(stream) = stream.filter(|s| !s.is_empty()) {
                    text.push_str(&format!("\n{name}:\n{stream}"));
                }
            }
        }
    }
    if log.truncated {
        text.push_str(&format!(
            "\n… {}",
            crate::tr!("Git-Ausgabe gekürzt (maximal 64 KiB pro Ausgabestrom).")
        ));
    }
    text
}

pub(crate) fn load_git_log(ctx: &egui::Context, app: &mut App) {
    let selected = egui::Id::new("merger-git-log-selected");
    let pending = egui::Id::new("merger-git-log-pending");
    type Pending = (u64, String, String);
    let open = ctx.data_mut(|d| d.remove_temp::<(u64, String)>(selected));
    if let Some((id, title, server)) = ctx.data(|d| d.get_temp::<Pending>(pending)) {
        let Some(response) = app.responses.remove(&id) else {
            return;
        };
        ctx.data_mut(|d| d.remove::<Pending>(pending));
        if app.server == server {
            match response
                .map_err(|error| error.message)
                .and_then(|value| serde_json::from_value(value).map_err(|error| error.to_string()))
            {
                Ok(log) => {
                    crate::conversation::open_factory_log_dialog(ctx, title, git_log_text(&log))
                }
                Err(error) => {
                    app.notice_error(crate::tr!("Git-Log konnte nicht geladen werden: {}", error))
                }
            }
        }
    }
    if let Some((sequence, title)) = open {
        if !app.online {
            app.notice_error(crate::tr!("Keine Verbindung zur Factory."));
            return;
        }
        if let Some(tab) = app.active_tab.checked_sub(1).and_then(|i| app.tabs.get(i)) {
            let id = app.next_request;
            app.next_request += 1;
            app.backend.request(
                id,
                "GET".into(),
                format!("/v1/projects/{}/merger/git/{sequence}", tab.project),
                serde_json::Value::Null,
            );
            ctx.data_mut(|d| d.insert_temp(pending, (id, title, app.server.clone())));
        }
    }
}

pub(crate) fn load_intent_validation_log(ctx: &egui::Context, app: &mut App) {
    let selected = egui::Id::new("intent-validation-log-selected");
    let pending = egui::Id::new("intent-validation-log-pending");
    let sampled = egui::Id::new("validation-detail-sampled");
    if ctx
        .data(|d| d.get_temp::<(u64, RequestId, String)>(pending))
        .is_none()
    {
        if let Some(run) =
            ctx.data(|d| d.get_temp::<factory_protocol::project_checks::Run>(script_dialog_id()))
        {
            let last = ctx.data(|d| d.get_temp::<(RequestId, std::time::Instant)>(sampled));
            let due = last.is_none_or(|(id, at)| id != run.id || at.elapsed().as_secs() >= 3);
            if app.online && !due {
                if let Some((_, at)) = last {
                    ctx.request_repaint_after(
                        std::time::Duration::from_secs(3).saturating_sub(at.elapsed()),
                    );
                }
            }
            if due && app.online {
                let id = app.next_request;
                app.next_request += 1;
                app.backend.request(
                    id,
                    "GET".into(),
                    format!("/v1/projects/{}/validations?run={}", run.project, run.id),
                    serde_json::Value::Null,
                );
                ctx.data_mut(|d| {
                    d.insert_temp(pending, (id, run.id, app.server.clone()));
                    d.insert_temp(sampled, (run.id, std::time::Instant::now()));
                });
            }
        }
    }
    if let Some(run) = ctx.data_mut(|d| d.remove_temp::<RequestId>(selected)) {
        if let Some(tab) = app.active_tab.checked_sub(1).and_then(|i| app.tabs.get(i)) {
            if app.online {
                let id = app.next_request;
                app.next_request += 1;
                app.backend.request(
                    id,
                    "GET".into(),
                    format!("/v1/projects/{}/validations?run={run}", tab.project),
                    serde_json::Value::Null,
                );
                ctx.data_mut(|d| d.insert_temp(pending, (id, run, app.server.clone())));
            } else {
                app.notice_error(crate::tr!("Keine Verbindung zur Factory."));
            }
        }
    }
    let Some((id, run, server)) = ctx.data(|d| d.get_temp::<(u64, RequestId, String)>(pending))
    else {
        return;
    };
    let Some(response) = app.responses.remove(&id) else {
        return;
    };
    ctx.data_mut(|d| d.remove::<(u64, RequestId, String)>(pending));
    if server != app.server {
        return;
    }
    let result = response.map_err(|error| error.message).and_then(|value| {
        serde_json::from_value::<Vec<factory_protocol::project_checks::Run>>(value)
            .map_err(|error| error.to_string())?
            .into_iter()
            .find(|row| row.id == run)
            .ok_or_else(|| crate::tr!("Validierungslauf nicht gefunden.").into())
    });
    match result {
        Ok(run) => ctx.data_mut(|d| d.insert_temp(script_dialog_id(), run)),
        Err(error) => app.notice_error(crate::tr!(
            "Validierungslog konnte nicht geladen werden: {}",
            error
        )),
    }
}

pub(crate) fn show_script_dialog(ctx: &egui::Context, app: &App) {
    show_native_dialog(ctx, app);
    let Some(cached) =
        ctx.data(|d| d.get_temp::<factory_protocol::project_checks::Run>(script_dialog_id()))
    else {
        return;
    };
    let tab = app.active_tab.checked_sub(1).and_then(|i| app.tabs.get(i));
    let observed = tab
        .filter(|tab| tab.project == cached.project)
        .and_then(|tab| {
            if tab.merger {
                tab.merger_validations
                    .iter()
                    .find(|r| r.id == cached.id)
                    .map(|r| r.as_ref())
            } else {
                app.releases
                    .overviews
                    .get(&cached.project)?
                    .validations
                    .iter()
                    .find(|r| r.id == cached.id)
            }
        });
    let mut run = observed.unwrap_or(&cached).clone();
    if run.log.is_empty() {
        run.log = cached.log.clone();
    }
    let state = validation_status(&run.state);
    let size = crate::design::dialog_content_size(ctx.content_rect().size());
    let modal=egui::Modal::new(script_dialog_id().with(run.id))
        .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
        .show(ctx,|ui| {
            ui.set_width(size.x.min(1050.0));
            let close=design::dialog_header(ui,&format!("{} #{}",crate::tr!("Integrationsvalidierung"),run.integration)).clicked();
            ui.label(format!("{state} · {}",validation_action(&run.next_action)));
            if !app.online {ui.label(crate::tr!("Keine Verbindung zur Factory."));}
            ui.separator();
            egui::Frame::new().fill(egui::Color32::BLACK).inner_margin(10).show(ui,|ui| {
                let height=(size.y-ui.min_rect().height()-88.0).max(24.0);
                egui::ScrollArea::vertical().max_height(height).min_scrolled_height(height)
                    .auto_shrink([false,false]).stick_to_bottom(run.state=="running")
                    .scroll_source(egui::scroll_area::ScrollSource {drag:false,..Default::default()})
                    .show(ui,|ui| {
                        let runner=run.runner.map(|id|id.to_string()).unwrap_or_else(||crate::tr!("Noch kein Runner").into());
                        let exit=run.exit_code.map(|code|code.to_string()).unwrap_or_else(||"—".into());
                        let details=format!("$ bash .factory/validate.sh\nCommit: {}\nRunner: {runner}\nExit: {exit}\n\n{}",run.commit,run.log);
                         crate::conversation::activity_prefix(ui,run.state=="running",|ui|
                             ui.add(egui::Label::new(egui::RichText::new(details).monospace()).wrap().selectable(true)));
                    });
            });
            close
        });
    let close = modal.inner || modal.should_close();
    ctx.data_mut(|d| {
        if close {
            d.remove::<factory_protocol::project_checks::Run>(script_dialog_id());
        } else if observed.is_some()
            && (cached.state != run.state
                || cached.log != run.log
                || cached.next_action != run.next_action)
        {
            d.insert_temp(script_dialog_id(), run.clone());
        }
    });
}

pub(super) fn show_native_dialog(ctx: &egui::Context, app: &App) {
    type Selection = (std::sync::Arc<factory_core::ArchivedMessage>, usize);
    let Some((cached, index)) = ctx.data(|d| d.get_temp::<Selection>(native_dialog_id())) else {
        return;
    };
    let tab = app.active_tab.checked_sub(1).and_then(|i| app.tabs.get(i));
    let current = cached.message["id"]
        .as_str()
        .and_then(|id| {
            tab?.archives
                .values()
                .flatten()
                .filter(|entry| {
                    entry.message["id"] == id
                        && crate::conversation::archived_tool(entry, index).is_some()
                })
                .max_by_key(|entry| entry.sequence)
        })
        .unwrap_or(&cached);
    let Some(tool) = crate::conversation::archived_tool(current, index) else {
        return;
    };
    let size = design::dialog_content_size(ctx.content_rect().size());
    let modal = egui::Modal::new(native_dialog_id())
        .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
        .show(ctx, |ui| {
            ui.set_width(size.x.min(1050.0));
            let close = design::dialog_header(ui, crate::tr!("OpenCode-Skriptlog")).clicked();
            if !app.online {
                ui.label(crate::tr!("Keine Verbindung zur Factory."));
            }
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height((size.y - 80.0).max(24.0))
                .auto_shrink([false, false])
                .stick_to_bottom(matches!(
                    crate::conversation::tool_status(tool),
                    "running" | "streaming"
                ))
                .show(ui, |ui| crate::conversation::tool_row(ui, tool));
            close
        });
    let close = modal.inner || modal.should_close();
    if close {
        ctx.data_mut(|d| d.remove::<Selection>(native_dialog_id()));
    } else if !std::sync::Arc::ptr_eq(current, &cached) {
        ctx.data_mut(|d| d.insert_temp(native_dialog_id(), (current.clone(), index)));
    }
}

pub(crate) fn validation_status(state: &str) -> &str {
    match state {
        "queued" => crate::tr!("Wartet auf Runner"),
        "running" => crate::tr!("In Ausführung"),
        "succeeded" => crate::tr!("Erfolgreich"),
        "interrupted" => crate::tr!("Unterbrochen"),
        "failed" | "script_error" => crate::tr!("Fehlgeschlagen"),
        other => other,
    }
}

pub(crate) fn validation_action(action: &str) -> &str {
    match action {
        "waiting_runner" => crate::tr!("Wartet auf geeigneten Projekt-Runner"),
        "running" => crate::tr!("Validierung läuft"),
        "validated" => crate::tr!("Validierung erfolgreich"),
        "rechecked" => crate::tr!("Durch neueren Validierungslauf ersetzt"),
        "automatic_repair" => {
            crate::tr!("Die Factory leitet die automatische Reparatur nach dem Abbruch ein.")
        }
        "integrated_without_retry" => {
            crate::tr!("Ohne erneute Validierung in den Factory-Stand übernommen")
        }
        "repair_product" | "repair_scripts" => {
            crate::tr!("Integrator repariert die fehlgeschlagene Validierung")
        }
        "repair_integration" => crate::tr!("Integrator integriert die Skriptreparatur"),
        "runner_reconnect" => crate::tr!("Runner-Verbindung während der Validierung unterbrochen"),
        "validation_failed" => crate::tr!("Validierung fehlgeschlagen"),
        "diagnosing" => crate::tr!("Wartet auf den Integrator"),
        other => other,
    }
}

pub(super) fn target_title(branch: Option<&str>) -> &'static str {
    if matches!(branch, Some("main")) {
        crate::tr!("Integration in main")
    } else {
        crate::tr!("Integration in Zielbranch")
    }
}
