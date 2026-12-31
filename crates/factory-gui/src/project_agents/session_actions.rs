use super::*;

fn session_role(app: &App, index: usize) -> Option<&'static str> {
    let tab = &app.tabs[index];
    app.agents
        .sessions
        .get(&tab.root)
        .copied()
        .or_else(|| tab.merger.then_some("merger"))
}

fn role_sessions<'a>(app: &'a App, role: &'static str) -> impl Iterator<Item = &'a AgentSession> {
    app.agents
        .data
        .iter()
        .flat_map(|data| &data.sessions)
        .filter(move |s| s.role == role)
}

pub(crate) fn refresh_sessions_after_cleanup(app: &mut App) {
    app.agents.refresh = None;
}

pub(crate) fn session_actions(app: &mut App, ui: &egui::Ui, index: usize) -> Option<&'static str> {
    let role = session_role(app, index)?;
    refresh(app, ui, app.tabs[index].project);
    Some(role)
}

pub(crate) fn cleanup_title(role: &str) -> &'static str {
    if role == "merger" {
        crate::tr!("Integrator-Verlauf leeren")
    } else {
        crate::tr!("Alte Sessions löschen")
    }
}

pub(crate) fn cleanup_error<'a>(app: &'a App, project: ProjectId, role: &str) -> Option<&'a str> {
    app.agents
        .data
        .as_ref()
        .filter(|_| app.agents.project == Some(project))
        .and_then(|data| data.cleanup.get(role))
        .and_then(|cleanup| cleanup.error.as_deref())
}

pub(crate) fn show_session_actions(
    app: &mut App,
    ui: &egui::Ui,
    index: usize,
    role: &'static str,
    choose: Option<egui::Response>,
    delete: egui::Response,
) {
    let (project, root) = (app.tabs[index].project, app.tabs[index].root);
    #[cfg(test)]
    ui.data_mut(|d| {
        if let Some(choose) = &choose {
            d.insert_temp(egui::Id::new("test-agent-session-choose"), choose.rect);
        }
        d.insert_temp(
            egui::Id::new("test-agent-session-delete"),
            (delete.rect, delete.enabled()),
        );
    });
    let selected = choose.and_then(|choose| {
        egui::Popup::menu(&choose)
            .show(|ui| {
                for session in role_sessions(app, role) {
                    if ui
                        .selectable_label(
                            session.root == root,
                            crate::model::timestamp(session.created_unix_ms),
                        )
                        .clicked()
                    {
                        ui.close();
                        return Some(session.clone());
                    }
                }
                None
            })
            .and_then(|menu| menu.inner)
    });
    if delete.clicked() {
        app.agents.confirm_cleanup = true;
    }
    if app.agents.confirm_cleanup {
        let modal = egui::Modal::new(egui::Id::new("project-agent-session-cleanup")).show(ui.ctx(), |ui| {
            ui.heading(cleanup_title(role));
            if role == "merger" {
                ui.label(crate::tr!("Beendete Integrator-Sessions und der Projektverlauf werden geleert. Laufende Arbeit ist geschützt. Intent-, Prüf- und Git-Protokolle bleiben erhalten."));
            } else {
                ui.label(crate::tr!("Ältere beendete OpenCode-Sessions dieser Rolle werden dauerhaft gelöscht. Die aktuelle Session, laufende Arbeit und Intent-Logs bleiben erhalten."));
            }
            ui.horizontal(|ui| {
                let cancel = ui.button(crate::tr!("Abbrechen"));
                let confirm = ui.button(crate::tr!("Löschen"));
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-agent-session-confirm-cleanup"), confirm.rect));
                (cancel.clicked(), confirm.clicked())
            }).inner
        });
        if modal.should_close() || modal.inner.0 || modal.inner.1 {
            app.agents.confirm_cleanup = false;
        }
        if modal.inner.1 {
            app.write(
                cleanup_title(role),
                "POST",
                format!("/v1/projects/{project}/agents/{role}/cleanup"),
                serde_json::json!(DeleteSessions {
                    request_id: RequestId::new()
                }),
            );
            app.agents.refresh = None;
        }
    }
    if let Some(session) = selected {
        open_session(app, project, role, &session);
    }
}
