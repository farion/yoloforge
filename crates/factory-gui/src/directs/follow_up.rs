use super::*;

pub(crate) fn accepts_actions(direct: &Direct) -> bool {
    !direct.release_agent && direct.state != DirectState::Archived
}

pub(crate) fn suggestion(text: &str) -> Option<(Action, &str)> {
    factory_protocol::directs::suggestion(text).map(|(action, brief)| {
        (
            match action {
                SuggestedAction::FollowUp => Action::FollowUp,
                SuggestedAction::Release => Action::Release,
            },
            brief,
        )
    })
}

pub(crate) fn answer_id(command: CommandId, entry: &ArchivedMessage) -> String {
    entry.message["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{command}/{}", entry.sequence))
}

pub(crate) fn confirmed_follow_up(app: &mut App, key: &(String, CommandId, String), value: &Value) {
    if key.0 != app.server {
        return;
    }
    let Ok(ticket_id) = serde_json::from_value::<TicketId>(value["id"].clone()) else {
        return;
    };
    let Some(snapshot) = &mut app.snapshot else {
        return;
    };
    if let Some(chat) = std::sync::Arc::make_mut(snapshot)
        .directs
        .iter_mut()
        .find(|d| d.id == key.1)
    {
        let title = value["intent_title"]
            .as_str()
            .or(value["title"].as_str())
            .unwrap_or("Intent");
        chat.follow_ups
            .entry(key.2.clone())
            .or_insert_with(|| FollowUpIntent {
                ticket_id,
                title: title.into(),
            });
    }
}

pub(crate) fn intent_link(
    ui: &mut egui::Ui,
    app: &mut App,
    project: ProjectId,
    intent: &FollowUpIntent,
) {
    if ui.link(crate::tr!("{} öffnen", intent.title)).clicked() {
        if app
            .snapshot
            .as_ref()
            .is_some_and(|s| app.ticket_for_view(s, intent.ticket_id).is_some())
        {
            app.view_intent(intent.ticket_id);
        } else {
            app.open_intent_archive_row(project, intent.ticket_id);
        }
    }
}

pub(crate) fn action_link(
    ui: &mut egui::Ui,
    app: &mut App,
    direct: &Direct,
    message: &str,
    action: Action,
    brief: &str,
) {
    if let Some(intent) = direct
        .follow_ups
        .get(message)
        .filter(|_| action == Action::FollowUp)
    {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(GREEN, egui_phosphor::regular::CHECK);
            ui.colored_label(GREEN, crate::tr!("Folge-Intent erstellt ·"));
            intent_link(ui, app, direct.project_id, intent);
        });
        return;
    }
    if action == Action::Release && direct.release_deferred() {
        ui.label(crate::tr!("Release auf später verschoben."));
        let blocked = app
            .snapshot
            .as_ref()
            .and_then(|s| archive_blocker(app, s, direct));
        let link = design::disabled_tooltip(
            ui.add_enabled(
                blocked.is_none(),
                egui::Link::new(crate::tr!("Chat archivieren")),
            ),
            blocked,
        );
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("test-deferred-release-archive"), link.rect));
        if link.clicked() {
            confirm_archive(app, direct);
        }
        return;
    }
    let key = (app.server.clone(), direct.id, message.to_owned());
    if action != Action::Release && app.settings.executed_direct_actions.contains(&key) {
        ui.add_enabled(
            false,
            egui::Link::new(format!("{} {}", action.label(), crate::tr!("[ausgeführt]"))),
        );
        return;
    }
    let blocked = match action {
        Action::FollowUp => design::offline(app.online),
        Action::Release => crate::releases::blocked(app),
    };
    let link = ui.add_enabled(blocked.is_none(), egui::Link::new(action.label()));
    if design::disabled_tooltip(link, blocked).clicked() {
        match action {
            Action::FollowUp => {
                open_follow_up(app, direct.id, direct.project_id, None, brief.to_owned());
                if let Some(Dialog::Task(task)) = &mut app.dialog {
                    task.direct_action = Some(key);
                }
            }
            Action::Release => {
                crate::releases::open_context_from_direct(app, direct, brief);
            }
        }
    }
    if action == Action::Release {
        let path = format!("/v1/directs/{}/defer-release", direct.id);
        let blocked = design::offline(app.online)
            .or(design::incompatible(!app.snapshot.as_ref().is_some_and(
                |s| server_supports(s, DEFER_RELEASE_CAPABILITY),
            )))
            .or(design::pending(pending(app, &path)));
        let link = design::disabled_tooltip(
            ui.add_enabled(
                blocked.is_none(),
                egui::Link::new(crate::tr!("Ich release später")),
            ),
            blocked,
        );
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(egui::Id::new("test-defer-release"), link.rect));
        if link.clicked() {
            if let Some(command_id) = direct.current_command_id {
                app.write(
                    crate::tr!("Release auf später verschieben"),
                    "POST",
                    path,
                    json!(DeferDirectRelease {
                        request_id: RequestId::new(),
                        command_id
                    }),
                );
            }
        }
    }
}

pub(super) fn open_follow_up(
    app: &mut App,
    direct: CommandId,
    project: ProjectId,
    source: Option<CommandId>,
    prompt: String,
) {
    let mut dialog = Dialog::task(app.server.clone(), project, None);
    if let Dialog::Task(task) = &mut dialog {
        task.direct_conversion = Some((direct, source, false));
        task.draft.prompt = prompt;
    }
    app.dialog = Some(dialog);
}

pub(crate) fn follow_up_menu(ui: &mut egui::Ui, app: &mut App, index: usize, direct: &Direct) {
    if !accepts_actions(direct) {
        return;
    }
    let brief = app.tabs[index]
        .archives
        .iter()
        .flat_map(|(&command, entries)| entries.iter().map(move |entry| (command, entry)))
        .flat_map(|(command, entry)| {
            crate::conversation::reply_actions(
                command,
                entry,
                &crate::conversation::parts(&entry.message),
            )
            .offers
            .into_iter()
            .map(move |(key, brief)| (entry, key, brief))
        })
        .filter(|(_, key, _)| {
            !direct.follow_ups.contains_key(key)
                && !app.settings.executed_direct_actions.contains(&(
                    app.server.clone(),
                    direct.id,
                    key.clone(),
                ))
        })
        .max_by_key(|(entry, _, _)| (entry.captured_unix_ms, entry.sequence))
        .map(|(_, message, brief)| ((app.server.clone(), direct.id, message), brief.to_owned()));
    if let Some((key, brief)) = brief {
        if design::button(
            ui,
            egui::Button::new(Action::FollowUp.label()),
            design::offline(app.online),
        )
        .clicked()
        {
            open_follow_up(app, direct.id, direct.project_id, None, brief);
            if let Some(Dialog::Task(task)) = &mut app.dialog {
                task.direct_action = Some(key);
            }
            ui.close();
        }
    }
    if design::button(
        ui,
        egui::Button::new(Action::Release.label()),
        crate::releases::blocked(app),
    )
    .clicked()
    {
        crate::releases::open_new_from_direct(app, direct);
        ui.close();
    }
}
