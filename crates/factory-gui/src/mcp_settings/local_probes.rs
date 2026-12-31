use super::*;

impl LocalProbe {
    pub(super) fn update(&mut self, ui: &egui::Ui, app: &mut App) {
        if let Some(result) = self.request.and_then(|id| app.responses.remove(&id)) {
            self.request = None;
            match result
                .ok()
                .and_then(|value| serde_json::from_value::<LocalMcpProbeView>(value).ok())
            {
                Some(view) if view.status == LocalMcpProbeStatus::Pending => {
                    self.job = Some(view.id);
                    self.next = Some(Instant::now() + Duration::from_secs(1));
                }
                Some(view) => {
                    self.job = None;
                    self.result = Some(view.status);
                    match view.status {
                        LocalMcpProbeStatus::ProgramMissing => app.notice_error(crate::tr!(
                            "Das MCP-Programm fehlt auf dem Runner oder ist nicht ausführbar."
                        )),
                        LocalMcpProbeStatus::Unavailable => app.notice_error(crate::tr!(
                            "Der lokale MCP hat nicht erfolgreich geantwortet."
                        )),
                        _ => {}
                    }
                }
                None => {
                    self.job = None;
                    self.result = None;
                    app.notice_error(crate::tr!(
                        "Der lokale MCP-Test konnte nicht abgeschlossen werden."
                    ));
                }
            }
        }
        if let (Some(job), Some(next)) = (self.job, self.next) {
            if app.online && self.request.is_none() && next <= Instant::now() {
                self.request = Some(ephemeral(
                    app,
                    "GET",
                    format!("/v1/mcp/local-tests/{job}"),
                    Value::Null,
                ));
            }
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut App,
        entry: &LocalMcp,
        revision: Revision,
        saved: bool,
        blocked: Option<&str>,
    ) {
        let active = self.request.is_some() || self.job.is_some();
        if active {
            if self.target == entry.id {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(crate::tr!("Verbindung wird auf dem Runner getestet …"));
                });
            }
            return;
        }
        let runners: Vec<_> = app
            .snapshot
            .as_ref()
            .into_iter()
            .flat_map(|snapshot| &snapshot.runners)
            .filter(|runner| {
                !app.runner_removed(runner.id)
                    && entry.enabled_on(runner.id)
                    && runner
                        .capabilities
                        .iter()
                        .any(|c| c == LOCAL_MCP_PROBE_CAPABILITY)
            })
            .map(|runner| (runner.id, runner.name.clone()))
            .collect();
        if self
            .runner
            .is_none_or(|id| !runners.iter().any(|(runner, _)| *runner == id))
        {
            self.runner = runners.first().map(|(id, _)| *id);
        }
        ui.horizontal_wrapped(|ui| {
            if !runners.is_empty() {
                let old = self.runner;
                let selector = egui::ComboBox::from_id_salt("local-mcp-probe-runner")
                    .selected_text(
                        runners
                            .iter()
                            .find(|(id, _)| Some(*id) == self.runner)
                            .map_or(crate::tr!("Runner wählen"), |(_, n)| n),
                    )
                    .show_ui(ui, |ui| {
                        for (id, name) in &runners {
                            ui.selectable_value(&mut self.runner, Some(*id), name);
                        }
                    });
                design::action_tooltip(ui, selector.response, None);
                if old != self.runner {
                    self.result = None;
                }
            }
            if design::button(
                ui,
                egui::Button::new(crate::tr!("Gespeicherte Verbindung testen")),
                blocked
                    .or((!saved).then_some(crate::tr!("Speichere zuerst den MCP.")))
                    .or(self
                        .runner
                        .is_none()
                        .then_some(crate::tr!("Ordne einen unterstützten Runner zu."))),
            )
            .clicked()
            {
                self.request = Some(ephemeral(
                    app,
                    "POST",
                    format!("{CATALOG}/{}/test", entry.id),
                    json!({"runner":self.runner,"expected_revision":revision}),
                ));
                self.target.clone_from(&entry.id);
                self.result = None;
            }
            if self.target == entry.id && self.result == Some(LocalMcpProbeStatus::Connected) {
                ui.label(crate::tr!("Verbunden"));
            }
        });
    }
}

pub(super) fn entry_fields(
    ui: &mut egui::Ui,
    app: &App,
    entry: &mut LocalMcp,
    blocked: Option<&str>,
) {
    // Clean confirmed removals from this editable draft, without writing settings
    // until the user explicitly saves. Merely offline runners remain assigned.
    entry.runners.retain(|id| !app.runner_removed(*id));
    entry.excluded_runners.retain(|id| !app.runner_removed(*id));
    design::settings_field(ui, "Name", |ui| {
        ui.add(design::singleline(&mut entry.name).char_limit(80));
    });
    design::settings_field(
        ui,
        crate::tr!("Absoluter Programmpfad auf dem Runner"),
        |ui| {
            if let Some(executable) = entry.command.first_mut() {
                ui.add(design::singleline(executable).char_limit(512));
            }
        },
    );
    let mut remove = None;
    for (index, value) in entry.command.iter_mut().enumerate().skip(1) {
        ui.horizontal(|ui| {
            ui.add(
                design::singleline(value)
                    .hint_text(design::input_hint(&format!("Argument {index}")))
                    .char_limit(512),
            );
            if design::icon_button(
                ui,
                egui_phosphor::regular::X,
                crate::tr!("Argument entfernen"),
                blocked,
            )
            .clicked()
            {
                remove = Some(index);
            }
        });
        ui.add_space(design::SETTINGS_FIELD_GAP);
    }
    if let Some(index) = remove {
        entry.command.remove(index);
    }
    if design::button(
        ui,
        egui::Button::new(crate::tr!("Argument hinzufügen")),
        blocked.or((entry.command.len() >= 32)
            .then_some(crate::tr!("Maximal 32 Befehlsargumente sind erlaubt."))),
    )
    .clicked()
    {
        entry.command.push(String::new());
    }
    ui.add_space(design::SETTINGS_FIELD_GAP);
    ui.label(crate::tr!("Zugeordnete Runner"));
    if let Some(snapshot) = &app.snapshot {
        for runner in &snapshot.runners {
            if app.runner_removed(runner.id) {
                continue;
            }
            if runner
                .capabilities
                .iter()
                .any(|c| c == LOCAL_MCP_CAPABILITY)
                || entry.runners.contains(&runner.id)
            {
                runner_membership(ui, entry, runner.id, &runner.name);
            }
        }
        for id in entry.runners.clone() {
            if !snapshot.runners.iter().any(|runner| runner.id == id) {
                runner_membership(ui, entry, id, &format!("Runner {id}"));
            }
        }
    }
}

pub(super) fn runner_membership(ui: &mut egui::Ui, entry: &mut LocalMcp, id: RunnerId, name: &str) {
    let mut enabled = entry.enabled_on(id);
    if design::action_widget(ui, egui::Checkbox::new(&mut enabled, name), None).changed() {
        set_runner_enabled(entry, id, enabled);
    }
}

pub(super) fn set_runner_enabled(entry: &mut LocalMcp, id: RunnerId, enabled: bool) {
    let (list, include) = if entry.all_runners {
        (&mut entry.excluded_runners, !enabled)
    } else {
        (&mut entry.runners, enabled)
    };
    list.retain(|runner| *runner != id);
    if include {
        list.push(id);
    }
}
