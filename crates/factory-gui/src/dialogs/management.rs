use super::*;

pub(super) fn structured_editor(ui: &mut egui::Ui, value: &mut Value, key: &str) -> bool {
    ui.push_id(key, |ui| match value {
        Value::Object(map) => {
            let mut valid = true;
            for (key, value) in map {
                if key == "request_id" {
                    continue;
                }
                ui.label(field_label(key));
                valid &= structured_editor(ui, value, key);
            }
            valid
        }
        Value::Bool(v) => {
            design::action_widget(ui, egui::Checkbox::new(v, crate::tr!("Aktiviert")), None);
            true
        }
        Value::String(v) => {
            let rows = if v.contains('\n') { 4 } else { 1 };
            ui.add(
                design::multiline(v)
                    .desired_rows(rows)
                    .desired_width(f32::INFINITY),
            );
            true
        }
        _ => {
            let id = ui.make_persistent_id("json-value");
            let mut text = ui
                .data_mut(|d| d.get_temp::<String>(id))
                .unwrap_or_else(|| value.to_string());
            if ui
                .add(
                    design::multiline(&mut text)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY),
                )
                .changed()
            {
                ui.data_mut(|d| d.insert_temp(id, text.clone()));
            }
            match serde_json::from_str(&text) {
                Ok(v) => {
                    *value = v;
                    true
                }
                Err(_) => {
                    ui.colored_label(
                        RED,
                        crate::tr!("Ungültiger JSON-Wert. Bitte korrigieren; Senden ist gesperrt."),
                    );
                    false
                }
            }
        }
    })
    .inner
}

pub(super) fn management_editor(
    ui: &mut egui::Ui,
    value: &mut Value,
    key: &str,
    app: &App,
    staged: bool,
) -> bool {
    if matches!(
        key,
        "expected"
            | "project_id"
            | "command_id"
            | "operation"
            | "runtime"
            | "expected_proof"
            | "repository_source"
            | "kind"
            | "action"
    ) {
        json_read(ui, value);
        return true;
    }
    if let Value::Object(map) = value {
        let mut valid = true;
        let mut names = map.keys().cloned().collect::<Vec<_>>();
        names.sort_by_key(|name| (field_rank(name), name.clone()));
        for name in names {
            if name == "request_id"
                || (staged
                    && matches!(
                        name.as_str(),
                        "expected_revision" | "expected_stream_revision"
                    ))
                || (app.models.managed()
                    && key == "profile"
                    && matches!(name.as_str(), "provider_id" | "model_id"))
            {
                continue;
            }
            let v = map.get_mut(&name).expect("existing key");
            ui.push_id(&name, |ui| {
                ui.label(field_label(&name));
                valid &= management_editor(ui, v, &name, app, staged);
            });
        }
        return valid;
    }
    if let Some(s) = &app.snapshot {
        let options: Option<Vec<(Value, String)>> = match key {
            "runner_id" | "target_runner" => Some(
                s.runners
                    .iter()
                    .map(|r| {
                        (
                            json!(r.id),
                            format!("{} · {:?} · {}", r.name, r.connection, r.id),
                        )
                    })
                    .collect(),
            ),
            "stream_id" => Some(
                s.streams
                    .iter()
                    .filter(|w| Some(w.project_id) == app.settings.project)
                    .map(|w| (json!(w.id), format!("{} · {:?}", w.goal, w.status)))
                    .collect(),
            ),
            "checkpoint_command" | "review_command" => Some(
                s.commands
                    .iter()
                    .filter(|c| {
                        command_project(s, c) == app.settings.project
                            && c.kind
                                == if key == "checkpoint_command" {
                                    CommandKind::Checkpoint
                                } else {
                                    CommandKind::ReviewCheckpoint
                                }
                    })
                    .map(|c| (json!(c.id), format!("{} · {}", c.id, command_status(c))))
                    .collect(),
            ),
            "role" => Some(
                [
                    ("operator", "Operator"),
                    ("admin", "Administrator"),
                    ("runner", "Runner"),
                ]
                .into_iter()
                .map(|(v, t)| (json!(v), t.into()))
                .collect(),
            ),
            "transport" => Some(vec![
                (json!("local"), crate::tr!("Auf diesem Rechner").into()),
                (
                    json!("ssh"),
                    crate::tr!("Über das SSH-Profil des Runners").into(),
                ),
            ]),
            "status" => Some(
                [
                    ("backlog", "Backlog"),
                    ("ready", crate::tr!("Bereit")),
                    ("in_progress", crate::tr!("In Bearbeitung")),
                    (
                        "recovery_queued",
                        crate::model::intent_status_label(TicketState::RecoveryQueued),
                    ),
                    ("review", "Review"),
                    ("done", crate::tr!("Abgeschlossen")),
                    ("cancelled", crate::tr!("Abgebrochen")),
                ]
                .into_iter()
                .map(|(v, t)| (json!(v), t.into()))
                .collect(),
            ),
            _ => None,
        };
        if let Some(options) = options {
            let label = options.iter().find(|(v, _)| v == value).map_or_else(
                || {
                    if value.is_null() {
                        crate::tr!("Keine Auswahl").into()
                    } else {
                        value.to_string()
                    }
                },
                |(_, label)| label.clone(),
            );
            let selector = egui::ComboBox::from_id_salt(key)
                .selected_text(label)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    if key == "runner_id" {
                        ui.selectable_value(
                            value,
                            Value::Null,
                            crate::tr!(
                                "Keine Bindung (nur bei gerätebezogener Runner-Rolle erforderlich)"
                            ),
                        );
                    }
                    for (v, label) in options {
                        ui.selectable_value(value, v, label);
                    }
                })
                .response
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            design::action_tooltip(ui, selector, None);
            return true;
        }
        if matches!(key, "runner_ids" | "ticket_ids" | "depends_on") {
            let options = if key == "runner_ids" {
                s.runners
                    .iter()
                    .map(|r| (json!(r.id), format!("{} · {:?}", r.name, r.connection)))
                    .collect::<Vec<_>>()
            } else {
                s.tickets
                    .iter()
                    .filter(|t| {
                        Some(t.project_id) == app.settings.project && t.status != TicketState::Draft
                    })
                    .map(|t| (json!(t.id), task_summary(s, t)))
                    .collect()
            };
            let mut values = value.as_array().cloned().unwrap_or_default();
            for (id, label) in options {
                let mut checked = values.contains(&id);
                if design::action_widget(ui, egui::Checkbox::new(&mut checked, label), None)
                    .changed()
                {
                    if checked {
                        values.push(id);
                    } else {
                        values.retain(|v| v != &id);
                    }
                }
            }
            *value = json!(values);
            return true;
        }
    }
    if matches!(key, "work" | "orchestration" | "memory") {
        let mut unlimited = value.is_null();
        if design::action_widget(
            ui,
            egui::Checkbox::new(&mut unlimited, crate::tr!("Unbegrenzt")),
            None,
        )
        .changed()
        {
            *value = if unlimited { Value::Null } else { json!(0) };
        }
        if unlimited {
            return true;
        }
    }
    if let Value::Number(number) = value {
        if let Some(mut n) = number.as_u64() {
            if design::number(ui, &mut n).changed() {
                *value = json!(n);
            }
            return true;
        }
    }
    structured_editor(ui, value, key)
}

pub(crate) fn devices(ui: &mut egui::Ui, app: &mut App, devices: &[Device]) {
    let active: Vec<_> = devices.iter().filter(|device| !device.revoked).collect();
    if active.is_empty() {
        ui.label(crate::tr!("Keine aktiven Gerätezugänge."));
    }
    for device in active {
        let path = format!("/v1/devices/{}/revoke", device.id);
        let pending = app
            .settings
            .pending
            .iter()
            .any(|r| r.server == app.server && r.path == path);
        design::task_row_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    let revoke = design::button(ui, egui::Button::new(crate::tr!("Widerrufen …")),
                        pending.then_some(crate::tr!("Widerruf ausstehend")).or(design::offline(app.online))
                        .or((!app.access.as_ref().is_some_and(|a| a.role == DeviceRole::Admin)).then_some(crate::tr!("Ein Admin-Zugang ist erforderlich."))));
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-device-revoke", device.id)), revoke.rect));
                    if revoke.clicked() {
                        let own = app.access.as_ref().is_some_and(|a| a.device_id == Some(device.id));
                        app.dialog = Some(Dialog::form(crate::tr!("Gerätezugang widerrufen"),
                            &crate::tr!("Zugang für „{}“ dauerhaft sperren? Das Gerät kann sich danach nicht mehr verbinden.{}", device.name, if own { crate::tr!(" Das betrifft auch diese Desktop-Verbindung.") } else { "" }),
                            "POST", format!("/v1/devices/{}/revoke", device.id), Value::Null));
                    }
                    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 0.0),
                        egui::Layout::top_down(egui::Align::LEFT), |ui| {
                            ui.add(egui::Label::new(egui::RichText::new(&device.name).strong()).truncate())
                                .on_hover_text(&device.name);
                            ui.colored_label(MUTED, match device.role {
                                DeviceRole::Admin => "Administration",
                                DeviceRole::Operator => crate::tr!("Bedienung"),
                                DeviceRole::Runner => crate::tr!("Runner-Zugang"),
                            });
                            if app.access.as_ref().is_some_and(|a| a.device_id == Some(device.id)) {
                                ui.label(crate::tr!("Dieser Desktop"));
                            }
                            if pending { ui.colored_label(AMBER, crate::tr!("Widerruf ausstehend")); }
                        });
                });
            });
        });
    }
}

pub(crate) fn read_content(ui: &mut egui::Ui, app: &mut App, value: &Value, path: &str) {
    if path.starts_with("ssh-profile/") {
        let mut body = value.clone();
        if body["profile"].is_null() {
            body["profile"] = json!({"host":"","server":"http://127.0.0.1:7432","journal":"","opencode_registration":null});
        }
        ui.label(crate::tr!("Lokales SSH-Profil für nichtinteraktive Runner-Helfer. Hostschlüssel und Zugangsdaten bleiben in der normalen SSH-Konfiguration."));
        if ui.button(crate::tr!("SSH-Profil bearbeiten …")).clicked() {
            app.dialog = Some(Dialog::form(crate::tr!("SSH-Profil speichern"), crate::tr!("Absolute Pfade auf dem Runnerhost angeben. Eine zwischenzeitliche Änderung desselben Profils wird nicht überschrieben."), "LOCAL_SSH_SAVE", path.into(), body));
        }
        if !value["profile"].is_null() && ui.button(crate::tr!("SSH-Profil entfernen …")).clicked()
        {
            let mut body = value.clone();
            body["profile"] = Value::Null;
            app.dialog = Some(Dialog::form(
                crate::tr!("SSH-Profil entfernen"),
                crate::tr!("Die lokale SSH-Zuordnung entfernen; keine Runner oder Sessions werden beendet."),
                "LOCAL_SSH_SAVE",
                path.into(),
                body,
            ));
        }
    } else if let Ok(question) = serde_json::from_value::<Question>(value.clone()) {
        crate::conversation::question(ui, &question, None);
        return;
    } else if let Ok(snapshot) = serde_json::from_value::<Snapshot>(value.clone()) {
        let selected_project = app.settings.project;
        for w in snapshot
            .streams
            .iter()
            .filter(|w| Some(w.project_id) == selected_project)
        {
            app::card().show(ui, |ui| {
                ui.strong(&w.goal);
                ui.label(format!("{:?} · Runner {}", w.status, w.runner_id));
                for (label, kind) in [(crate::tr!("Vorbereiten …"), CommandKind::PrepareWorkspace), (crate::tr!("OpenCode prüfen …"), CommandKind::CheckOpenCode)] {
                    if ui.button(label).clicked() { app.dialog = Some(Dialog::form(label, crate::tr!("Technischen Auftrag an diesen Arbeitsbereich senden. Die Serverrevision schützt vor parallelen Änderungen."), "POST", format!("/v1/streams/{}/commands", w.id), json!(EnqueueCommand { request_id: RequestId::new(), expected_revision: w.revision, kind, prompt: None }))); }
                }
                for c in snapshot.commands.iter().filter(|c| c.stream_id == w.id) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("{:?} · {}", c.kind, command_status(c)));
                        ui.menu_button(crate::tr!("Verwalten …"), |ui| app.command_menu(ui, c));
                    });
                    ui.collapsing(crate::tr!("Auftrag {}", c.id), |ui| json_read(ui, &json!(c)));
                }
            });
        }
    } else if path.ends_with("/runtime-binding") {
        if let Ok(binding) = serde_json::from_value::<RuntimeBinding>(value.clone()) {
            ui.label(crate::tr!(
                "Container {} · gestartet {}",
                binding.runtime.container_id,
                binding.runtime.started_at
            ));
            if ui
                .button(crate::tr!("Diese Runtime gezielt beenden …"))
                .clicked()
            {
                let revision = app
                    .snapshot
                    .as_ref()
                    .and_then(|s| s.streams.iter().find(|w| w.id == binding.stream_id))
                    .map_or(Revision(0), |w| w.revision);
                app.dialog = Some(Dialog::form(crate::tr!("Runtime unwiderruflich beenden"), crate::tr!("Nur die bestätigte dedizierte Runtime wird entfernt. Hintergrundprozesse werden erst nach bestätigtem Stopp als beendet behandelt. Worktree und Volumes bleiben erhalten; Archiv kann unvollständig sein."), "POST", format!("/v1/commands/{}/termination", binding.command_id), json!(RequestTermination { request_id: RequestId::new(), expected_stream_revision: revision, runtime: binding.runtime, previous_request: None, reason: String::new() })));
            }
        } else {
            ui.label(crate::tr!("Keine bestätigte dedizierte Container-Runtime verfügbar. Native Sessionsteuerung ist getrennt über den Arbeitsbereich möglich."));
        }
    } else if path.ends_with("/files") {
        if let Ok(index) = serde_json::from_value::<ArchiveBlobIndex>(value.clone()) {
            let command = path
                .split('/')
                .nth(3)
                .and_then(|s| s.parse::<CommandId>().ok());
            if index.files.is_empty() {
                ui.label(crate::tr!("Keine separat gesicherten Dateien. Inline-Anhänge und Unverfügbarkeitsgründe stehen zusätzlich bei der Originalnachricht."));
            }
            for file in index.files {
                app::card().show(ui, |ui| {
                    ui.strong(&file.name);
                    ui.label(crate::tr!(
                        "{} · {} Bytes · erfasst {}",
                        file.mime,
                        file.bytes,
                        timestamp(file.captured_unix_ms)
                    ));
                    ui.colored_label(MUTED, &file.sha256);
                    if let Some(command) = command {
                        if design::button(
                            ui,
                            egui::Button::new(crate::tr!("SHA256-geprüft exportieren …")),
                            design::offline(app.online),
                        )
                        .clicked()
                        {
                            app.backend.save_archive_file(
                                command,
                                file.sha256.clone(),
                                file.name.clone(),
                            );
                        }
                    }
                });
            }
        }
    } else if path == "/v1/devices" {
        if let Ok(devices) = serde_json::from_value::<Vec<Device>>(value.clone()) {
            self::devices(ui, app, &devices);
        }
        return;
    } else if let Ok(notes) = serde_json::from_value::<Vec<KnowledgeNote>>(value.clone()) {
        for note in notes {
            app::card().show(ui, |ui| {
            ui.strong(&note.title); ui.label(&note.content); ui.colored_label(MUTED, crate::tr!("Quelle: {} · Branch: {:?} · abgelöst: {}", note.source, note.branch, note.retired));
            if !note.retired && ui.button(crate::tr!("Wissen ablösen …")).clicked() { app.dialog = Some(Dialog::form(crate::tr!("Wissen ablösen"), crate::tr!("Der Eintrag bleibt historisch erhalten, wird aber nicht mehr automatisch als aktuelles Wissen verwendet."), "POST", format!("/v1/knowledge/{}/retire", note.id), json!(RetireKnowledge { request_id: RequestId::new(), expected_revision: note.revision }))); }
            ui.collapsing(crate::tr!("Metadaten"), |ui| json_read(ui, &json!(note)));
        });
        }
    } else if let Ok(policy) = serde_json::from_value::<SupervisorPolicy>(value.clone()) {
        ui.label(crate::tr!(
            "{} · {} Auswertungen verbleibend · Intervall {} s",
            if policy.enabled {
                crate::tr!("Aktiv")
            } else {
                crate::tr!("Deaktiviert")
            },
            policy.remaining_evaluations,
            policy.interval_seconds
        ));
    } else if let Ok(budget) = serde_json::from_value::<TokenBudget>(value.clone()) {
        if ui.button(crate::tr!("Tokenlimits ändern …")).clicked() {
            app.dialog = Some(Dialog::form(crate::tr!("Tokenbudget ändern"), crate::tr!("Limits gelten für beobachtete Tokenverbräuche. Fehlende historische Angaben sind keine Nullverbräuche. null bedeutet unbegrenzt."), "PUT", format!("/v1/projects/{}/token-budget", budget.project_id), json!(SetTokenBudget { request_id: RequestId::new(), expected_revision: budget.revision, limits: budget.limits })));
        }
    }
    ui.collapsing(crate::tr!("Vollständige Daten"), |ui| json_read(ui, value));
}

pub(super) fn field_label(key: &str) -> &str {
    match key {
        "key" => crate::tr!("Projektkürzel (z. B. TEST oder WOAI; neu: leer = automatisch)"),
        "confirm_name" => crate::tr!("Projektname zur Bestätigung"),
        "expected_revision" | "expected_stream_revision" => {
            crate::tr!("Erwartete Serverrevision (bei Konflikt aktuellen Stand prüfen)")
        }
        "name" => "Name",
        "repository" => crate::tr!("Repository / Quelle"),
        "base_branch" => crate::tr!("Basisbranch"),
        "provider_id" => crate::tr!("Anbieter-ID"),
        "model_id" => crate::tr!("Modell-ID"),
        "toolchain" => "Toolchain",
        "start_command" => crate::tr!("Startbefehl"),
        "test_command" => crate::tr!("Testbefehl"),
        "enabled" => crate::tr!("Automatik aktiv"),
        "paused" => crate::tr!("Pausiert"),
        "runner_ids" => "Runner-IDs",
        "runner_id" => "Runner-ID",
        "max_parallel" => crate::tr!("Maximal parallele Aufträge"),
        "max_sessions" => crate::tr!("Maximal arbeitende Factory-Sessions"),
        "evaluation_budget" => crate::tr!("Auswertungsbudget"),
        "interval_seconds" => crate::tr!("Intervall in Sekunden"),
        "stream_id" => crate::tr!("Arbeitsbereich-ID"),
        "reason" => crate::tr!("Begründung"),
        "goal" => crate::tr!("Ziel"),
        "title" => crate::tr!("Titel"),
        "description" => crate::tr!("Beschreibung"),
        "content" => crate::tr!("Inhalt"),
        "acceptance_criteria" => crate::tr!("Erfolgskriterien"),
        "priority" => crate::tr!("Priorität (0–3)"),
        "ticket_ids" => crate::tr!("Aufgaben-IDs"),
        "depends_on" => crate::tr!("Abhängigkeiten (Aufgaben-IDs)"),
        "role" => crate::tr!("Rolle"),
        "ttl_seconds" => crate::tr!("Gültigkeit in Sekunden"),
        "repository_path" => crate::tr!("Repositorypfad auf dem Runner"),
        "service_registration" => crate::tr!("OpenCode-Service-Registrierung auf dem Runner"),
        _ => key,
    }
}

pub(super) fn field_rank(key: &str) -> u8 {
    match key {
        "name" | "title" | "goal" | "operation" => 0,
        "repository" | "description" | "content" | "reason" => 10,
        "base_branch" | "acceptance_criteria" | "priority" | "transport" | "enabled" | "paused" => {
            20
        }
        "profile" | "provider_id" | "role" => 30,
        "model_id" | "setup" | "runner_id" | "runner_ids" => 40,
        "project_id"
        | "command_id"
        | "expected_revision"
        | "expected_stream_revision"
        | "expected" => 99,
        _ => 50,
    }
}

pub(super) fn current_revision(app: &App, path: &str, body: &Value) -> Option<(u64, Value)> {
    let s = app.snapshot.as_ref()?;
    if body.get("expected_revision").is_none() && body.get("expected_stream_revision").is_none() {
        return None;
    }
    let parts = path.split('/').collect::<Vec<_>>();
    match parts.get(2).copied()? {
        "projects" => {
            let id = parts
                .get(3)?
                .parse::<ProjectId>()
                .ok()
                .or_else(|| serde_json::from_value(body["project_id"].clone()).ok())?;
            match parts.get(4).copied() {
                Some("scheduler") => {
                    let p = s.scheduler_policies.iter().find(|p| p.project_id == id)?;
                    Some((p.revision.0, json!(p)))
                }
                Some("token-budget") => {
                    let p = s.token_budgets.iter().find(|p| p.project_id == id)?;
                    Some((p.revision.0, json!(p)))
                }
                Some("supervisor") => None,
                _ => {
                    let p = s.projects.iter().find(|p| p.id == id)?;
                    Some((p.revision.0, json!(p)))
                }
            }
        }
        "tickets" => {
            let id = parts.get(3)?.parse::<TicketId>().ok()?;
            let t = s.tickets.iter().find(|t| t.id == id)?;
            Some((t.revision.0, json!(t)))
        }
        "streams" => {
            let id = parts.get(3)?.parse::<StreamId>().ok()?;
            let w = s.streams.iter().find(|w| w.id == id)?;
            Some((w.revision.0, json!(w)))
        }
        "commands" => {
            let id = parts.get(3)?.parse::<CommandId>().ok()?;
            let c = s.commands.iter().find(|c| c.id == id)?;
            let w = s.streams.iter().find(|w| w.id == c.stream_id)?;
            Some((w.revision.0, json!(w)))
        }
        _ => None,
    }
}
