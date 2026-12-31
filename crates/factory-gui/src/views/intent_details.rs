use super::*;

impl App {
    pub(super) fn task_details(&mut self, ui: &mut egui::Ui, id: TicketId) {
        if ui.button(crate::tr!("‹ Zur Aufgabenliste")).clicked() {
            self.detail = None;
            return;
        }
        let Some(s) = self.snapshot.clone() else {
            return;
        };
        let Some(t) = s.tickets.iter().find(|t| t.id == id) else {
            ui.colored_label(AMBER, crate::tr!("Aufgabe nicht mehr verfügbar."));
            return;
        };
        let payload = self.task_data(t);
        let complete = payload.is_some();
        let t = payload.as_deref().unwrap_or(t);
        ui.horizontal(|ui| {
            if !t.key.is_empty() {
                design::ticket_pill(ui, &t.key);
            }
            ui.heading(task_text(&s, t))
                .on_hover_text(task_preview_source(&s, t));
        });
        if !complete && self.online {
            if design::button(
                ui,
                egui::Button::new(crate::tr!("Anhänge erneut laden")),
                self.task_loading
                    .contains_key(&t.id)
                    .then_some(crate::tr!("Anhänge werden bereits geladen.")),
            )
            .clicked()
            {
                self.task_errors.remove(&t.id);
            }
        }
        ui.horizontal_wrapped(|ui| {
             intent_status_badge(ui, &s, t, self.online && self.factory_flow.animations_enabled());
            if let Some(name) = crate::runner_status::Offline::intent(&s, t).name() { ui.colored_label(MUTED, name); }
            design::token_pill(ui, design::token_label(task_tokens(&s, t)).as_deref());
            if t.status.permits("accept") {
                ui.menu_button(crate::tr!("Weitere Intent-Aktionen"), |ui| self.intent_accept_menu(ui, &s, t));
            }
            self.intent_management_actions(ui, &s, t, false);
            if ui.button(crate::tr!("Technisches Ticket bearbeiten …")).clicked() { self.dialog = Some(Dialog::form(crate::tr!("Ticket bearbeiten"), crate::tr!("Status und Metadaten des Tickets ändern. Eine Änderung beendet keine laufenden Prozesse."), "PATCH", format!("/v1/tickets/{}", t.id), json!(UpdateTicket { request_id: RequestId::new(), expected_revision: t.revision, title: Some(t.title.clone()), description: Some(t.description.clone()), acceptance_criteria: Some(t.acceptance_criteria.clone()), priority: Some(t.priority), status: Some(t.status) }))); }
            if ui.button(crate::tr!("Abhängigkeiten …")).clicked() { self.dialog = Some(Dialog::form(crate::tr!("Abhängigkeiten"), crate::tr!("Alle vorausgesetzten Aufgaben müssen abgeschlossen sein. IDs gelten innerhalb desselben Projekts."), "POST", format!("/v1/tickets/{}/dependencies", t.id), json!(SetDependencies { request_id: RequestId::new(), expected_revision: t.revision, depends_on: t.depends_on.clone() }))); }
            if design::button(ui, egui::Button::new(crate::tr!("Exportieren …")),
                (!complete).then_some(crate::tr!("Die vollständigen Intent-Daten müssen zuerst geladen werden."))).clicked() { self.backend.save_json("aufgabe.json", json!(t)); }
        });
        egui::ScrollArea::vertical()
            .id_salt(("task-detail", id))
            .show(ui, |ui| {
                ui.label(RichText::new(crate::tr!("Vollständiger Arbeitsauftrag")).strong());
                ui.add(
                    egui::Label::new(t.prompt.as_deref().unwrap_or(&t.description))
                        .wrap()
                        .selectable(true),
                );
                for (i, image) in t.images.iter().enumerate() {
                    ui.label(&image.name);
                    if !complete {
                        continue;
                    }
                    if ui.button(crate::tr!("Originalbild speichern …")).clicked() {
                        self.backend
                            .save_input_file(image.name.clone(), image.data.clone());
                    }
                    self.image_thumbnail(
                        ui,
                        format!("task/{}/{}/{i}", t.id, t.revision.0),
                        image,
                        egui::vec2(360.0, 220.0),
                    )
                    .on_hover_text(&image.name);
                }
                for file in &t.files {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("{} · {}", file.name, file.mime));
                        if design::button(
                            ui,
                            egui::Button::new(crate::tr!("Datei speichern …")),
                            (!complete).then_some(crate::tr!(
                                "Die vollständigen Intent-Daten müssen zuerst geladen werden."
                            )),
                        )
                        .clicked()
                        {
                            self.backend
                                .save_input_file(file.name.clone(), file.data.clone());
                        }
                    });
                }
                ui.separator();
                if let Some(note) = visible_routing_note(t) {
                    design::routing_note_spacing(ui);
                    ui.colored_label(
                        crate::runner_status::Offline::intent(&s, t)
                            .color(intent_wait_color(t.status, t.state_changed_unix_ms)),
                        note,
                    );
                }
                if t.status == TicketState::IntegrationQueued
                    && ui.link(crate::tr!("Zu Sync")).clicked()
                {
                    self.set_project(Some(t.project_id));
                    self.set_page(Page::Synchronization);
                }
                if let Some(c) = task_command(&s, t) {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Log").clicked() {
                            self.navigate(Target::Diagnose(Some(t.project_id)));
                        }
                        ui.menu_button(crate::tr!("Verwaltung …"), |ui| self.command_menu(ui, c));
                    });
                    ui.collapsing(
                        crate::tr!("Auftrag, Ausführungsprofil, Fortschritt und Ergebnis"),
                        |ui| json_read(ui, &json!(c)),
                    );
                    if s.payloads_deferred
                        && ui
                            .button(crate::tr!(
                                "Vollständigen Originalauftrag einschließlich Anhängen laden"
                            ))
                            .clicked()
                    {
                        self.read(
                            crate::tr!("Originalauftrag"),
                            format!("/v1/commands/{}", c.id),
                        );
                    }
                }
                ui.collapsing(crate::tr!("Alle Aufgaben-Metadaten"), |ui| {
                    json_read(ui, &json!(t))
                });
            });
    }

    pub(crate) fn intent_problems(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        problems: Vec<(&IntentProblem, &Ticket)>,
    ) {
        let inactive_delete = s
            .server_capabilities
            .iter()
            .any(|cap| cap == DELETE_INACTIVE_TASK_CAPABILITY);
        for (problem, ticket) in problems {
            ui.push_id((ticket.id, problem.command_id), |ui| {
                    ui.scope(|ui| {
                        ui.strong(crate::tr!("Problem"));
                        let offline = crate::runner_status::Offline::intent(s, ticket);
                        ui.add(egui::Label::new(RichText::new(&problem.reason).color(offline.color(RED))).wrap().selectable(true));
                        let resetting = s.draft_resets.iter().any(|reset| reset.ticket_id == ticket.id);
                        if resetting {
                            ui.colored_label(offline.color(AMBER), crate::tr!("Wartet auf das Verwerfen von Session und Worktree"));
                        }
                        let work = task_command(s, ticket);
                        let after_merger = work.is_some_and(|c| s.commands.iter().skip_while(|other| other.id != c.id)
                            .skip(1).any(|other| other.stream_id == c.stream_id && is_merger(other)));
                        let can_reset = server_supports(s, DRAFT_RESET_CAPABILITY)
                            && (!after_merger || server_supports(s, MERGER_DRAFT_RESET_CAPABILITY))
                            && task_command(s, ticket).is_some_and(|c|
                                c.id == problem.command_id && c.kind == CommandKind::RunAgent && !c.requires_target_git()
                                && c.agent_spec.as_ref().is_some_and(|spec| !spec.read_only && spec.role.is_empty())
                                && matches!(&c.result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Failed
                                    || (agent.phase == AgentPhase::Succeeded && command_publication_blocked(c)))
                                && s.runners.iter().any(|r| r.id == c.runner_id
                                    && r.capabilities.iter().any(|cap| cap == DRAFT_RESET_CAPABILITY)
                                    && (!after_merger || r.capabilities.iter().any(|cap| cap == MERGER_DRAFT_RESET_CAPABILITY))));
                        let suggestion = problem.solution.map(|solution| match solution {
                            IntentSolution::ContinueSession => crate::tr!("Vorschlag: In derselben Session fortsetzen"),
                            IntentSolution::RetryWorkspace => crate::tr!("Vorschlag: Worktree erneut vorbereiten"),
                            IntentSolution::ReassignSession => crate::tr!("Vorschlag: Andere Session wählen lassen"),
                            IntentSolution::RetryIntegration => crate::tr!("Merge erneut starten"),
                        });
                        if let Some(suggestion) = suggestion { ui.label(suggestion); }
                        if let Some(mcp) = problem.mcp.as_ref() {
                            ui.horizontal_wrapped(|ui| {
                                if ui.button(crate::tr!("MCP-Einstellungen öffnen")).clicked() {
                                    let mut settings = crate::project_settings::ProjectSettings::factory();
                                    settings.selected = crate::project_settings::ProjectSection::Mcps;
                                    self.factory_settings = Some(settings);
                                    self.dialog = Some(Dialog::FactorySettings);
                                }
                                let path = format!("/v1/tasks/{}/skip-blocked-mcp", ticket.id);
                                let pending = self.settings.pending.iter().any(|r| r.server == self.server && r.path == path);
                                if mcp.optional && design::button(ui, egui::Button::new(crate::tr!("Ohne dieses MCP starten")),
                                    design::offline(self.online).or(design::pending(pending))).clicked() {
                                    self.write(crate::tr!("Ohne dieses MCP starten"), "POST", path, json!(SkipBlockedMcp {
                                        request_id: RequestId::new(), expected_revision: ticket.revision,
                                        previous_command: problem.command_id, mcp_id: mcp.id.clone(),
                                    }));
                                }
                            });
                        }
                        ui.horizontal_wrapped(|ui| {
                            let path = format!("/v1/tasks/{}", ticket.id);
                            let delete_path = format!("{path}/inactive");
                            let retry_path = format!("{path}/retry");
                            let accept_path = format!("{path}/accept-solution");
                            let reset_path = format!("{path}/return-to-draft");
                             let state_path = format!("/v1/tickets/{}/cancel", ticket.id);
                             let action_path = format!("{path}/action");
                             let busy = resetting || self.settings.pending.iter().any(|r| r.server == self.server
                                 && (r.path == delete_path || r.path == retry_path || r.path == accept_path
                                     || r.path == reset_path || r.path == state_path || r.path == action_path));
                            if let Some(command) = task_command(s, ticket)
                                .filter(|c| is_merger(c) && c.state == CommandState::Failed)
                            {
                                let stream_busy = s.commands.iter().any(|c| c.stream_id == command.stream_id
                                    && matches!(c.state, CommandState::Pending | CommandState::Accepted));
                                 let confirm = design::button(ui, egui::Button::new(crate::tr!("Als umgesetzt bestätigen")),
                                     design::offline(self.online).or(design::pending(busy))
                                        .or(design::incompatible(!server_supports(s, MANUAL_INTENT_ACCEPTANCE_CAPABILITY)))
                                        .or((ticket.status != TicketState::MergerExhausted).then_some(
                                            crate::tr!("Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt.")))
                                         .or(stream_busy.then_some(crate::tr!("In dieser Session läuft noch ein Auftrag."))));
                                #[cfg(test)]
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-intent-recovery-complete", ticket.id)), confirm.rect));
                                if confirm.clicked() {
                                    self.confirm_intent_state(ticket, TicketState::Done);
                                }
                            }
                            if server_supports(s, CANCEL_INTENT_CAPABILITY) && ticket.status.permits("cancel")
                                && design::icon_button(ui, egui_phosphor::regular::X_CIRCLE,
                                    crate::tr!("Intent abbrechen"), design::offline(self.online).or(design::pending(busy))).clicked()
                            {
                                self.confirm_intent_state(ticket, TicketState::Cancelled);
                            }
                            if let Some(suggestion) = suggestion {
                                let permitted = ticket.status.permits("retry") || ticket.status.permits("reconcile")
                                    || ticket.status.permits("prompt");
                                let accept = design::button(ui, egui::Button::new(crate::tr!("Lösung annehmen")),
                                    design::offline(self.online).or(design::pending(busy)).or((!permitted).then_some(
                                        crate::tr!("Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt."))));
                                #[cfg(test)]
                                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-intent-recovery-accept", ticket.id)), accept.rect));
                                if accept.clicked() {
                                    self.dialog = Some(Dialog::form(crate::tr!("Lösung annehmen"), suggestion, "POST",
                                        accept_path, json!(AcceptIntentSolution { request_id: RequestId::new(),
                                            expected_revision: ticket.revision, previous_command: problem.command_id })));
                                }
                            } else if retryable_task(s, ticket) && design::button(ui,
                                egui::Button::new(crate::tr!("Erneut einreihen")), design::offline(self.online).or(design::pending(busy))).clicked()
                            {
                                self.requeue_task(ticket);
                            }
                            if can_reset && design::button(ui, egui::Button::new(crate::tr!("Zurück zum Entwurf")), design::offline(self.online).or(design::pending(busy))).clicked() {
                                self.dialog = Some(Dialog::form(crate::tr!("Zurück zum Entwurf"),
                                    if after_merger {
                                        crate::tr!("Der Runner sichert die Worktrees und verwirft die alten Sessions. Prompt, Anhänge und bereits integrierte Ergebnisse bleiben erhalten. Noch nicht gestartete Folge-Intents werden neu zugeordnet.")
                                    } else {
                                        crate::tr!("Session und Worktree werden endgültig verworfen. Prompt, Anhänge und bereits integrierte Ergebnisse bleiben erhalten. Noch nicht gestartete Folge-Intents werden neu zugeordnet.")
                                    },
                                    "POST", reset_path, json!(ReturnIntentToDraft { request_id: RequestId::new(),
                                        expected_revision: ticket.revision, previous_command: problem.command_id })));
                            }
                            if inactive_delete && design::icon_button(ui, egui_phosphor::regular::TRASH,
                                crate::tr!("Intent löschen"), design::offline(self.online).or(design::pending(busy))).clicked()
                            {
                                self.dialog = Some(Dialog::form(
                                    crate::tr!("Intent löschen"),
                                    &crate::tr!("Intent „{}“ löschen? Der OpenCode-Verlauf und Dateien bleiben erhalten.", task_text(s, ticket)),
                                    "DELETE", delete_path, json!(DeleteInactiveTask { request_id: RequestId::new(),
                                        expected_revision: ticket.revision, execution_command: ticket.execution_command }),
                                ));
                            }
                        });
                    });
                });
        }
    }

    pub(super) fn confirm_intent_state(&mut self, ticket: &Ticket, status: TicketState) {
        if status == TicketState::Cancelled {
            self.dialog = Some(Dialog::form(
                crate::tr!("Intent abbrechen"),
                crate::tr!("Der Intent wird abgebrochen und bleibt im Archiv. Ein laufender Auftrag wird zum Stopp aufgefordert."),
                "POST",
                format!("/v1/tickets/{}/cancel", ticket.id),
                json!(factory_protocol::chat_admin::RevisionRequest {
                    request_id: RequestId::new(),
                    expected_revision: ticket.revision,
                }),
            ));
            return;
        }
        self.dialog = Some(Dialog::form(
            crate::tr!("Als umgesetzt bestätigen"),
            crate::tr!("Bestätige nur, wenn der Intent bereits umgesetzt ist. Der fehlgeschlagene Merger bleibt im Verlauf."),
            "POST",
            format!("/v1/tasks/{}/action", ticket.id),
            json!(RunIntentAction {
                request_id: RequestId::new(),
                expected_revision: ticket.revision,
                action: IntentAction::Accept,
            }),
        ));
    }
}
