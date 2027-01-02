use super::*;

impl App {
    pub(super) fn session_body(&mut self, ui: &mut egui::Ui, index: usize, height: f32) {
        self.session_body_contents(ui, index, height);
    }

    pub(super) fn session_body_contents(&mut self, ui: &mut egui::Ui, index: usize, height: f32) {
        conversation::session_surface(ui, height, |ui| self.session_content(ui, index));
    }

    pub(super) fn intent_accept_blocker(
        &self,
        snapshot: &Snapshot,
        ticket: &Ticket,
    ) -> Option<&'static str> {
        let path = format!("/v1/tasks/{}/action", ticket.id);
        design::offline(self.online)
            .or(design::incompatible(!server_supports(
                snapshot,
                INTENT_ACTION_CAPABILITY,
            )))
            .or(design::pending(
                self.settings
                    .pending
                    .iter()
                    .any(|r| r.server == self.server && r.path == path),
            ))
    }

    pub(super) fn accept_intent(&mut self, ticket: &Ticket) {
        let request = self.write(
            intent_action_label(IntentAction::Accept),
            "POST",
            format!("/v1/tasks/{}/action", ticket.id),
            json!(RunIntentAction {
                request_id: RequestId::new(),
                expected_revision: ticket.revision,
                action: IntentAction::Accept
            }),
        );
        self.factory_flow.accept_started(ticket.id, request);
        self.backend.context().request_repaint();
    }

    pub(super) fn intent_accept_control(
        &self,
        snapshot: &Snapshot,
        ticket: &Ticket,
    ) -> Option<(&'static str, &'static str, Option<&'static str>)> {
        ticket.status.permits("accept").then(|| {
            (
                egui_phosphor::regular::CHECK,
                intent_action_label(IntentAction::Accept),
                self.intent_accept_blocker(snapshot, ticket),
            )
        })
    }

    pub(crate) fn intent_accept_button(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        ticket: &Ticket,
    ) {
        if let Some((glyph, label, blocked)) = self.intent_accept_control(snapshot, ticket) {
            let response = design::intent_card_accept_action(ui, glyph, label, blocked);
            self.handle_intent_accept(ui, ticket, response);
        }
    }

    pub(super) fn handle_intent_accept(
        &mut self,
        _ui: &egui::Ui,
        ticket: &Ticket,
        response: egui::Response,
    ) {
        #[cfg(test)]
        _ui.data_mut(|d| {
            d.insert_temp(
                egui::Id::new(("test-intent-accept", ticket.id)),
                response.rect,
            )
        });
        if response.clicked() {
            self.accept_intent(ticket);
        }
    }

    pub(super) fn intent_accept_menu(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        ticket: &Ticket,
    ) {
        if ticket.status.permits("accept")
            && session_menu_item(
                ui,
                intent_action_label(IntentAction::Accept),
                self.intent_accept_blocker(snapshot, ticket),
            )
            .clicked()
        {
            self.accept_intent(ticket);
            ui.close();
        }
    }

    pub(super) fn intent_management_actions(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        t: &Ticket,
        in_menu: bool,
    ) {
        let item = |ui: &mut egui::Ui, label, blocked| {
            if in_menu {
                session_menu_item(ui, label, blocked)
            } else {
                design::button(ui, egui::Button::new(label), blocked)
            }
        };
        let draft = t.status == TicketState::Draft;
        let offline = design::offline(self.online);
        if server_supports(s, factory_protocol::mcp::INTENT_MCP_SELECTION_CAPABILITY)
            && item(ui, crate::tr!("MCPs ändern"), offline).clicked()
        {
            self.dialog = Some(Dialog::SessionOptions(
                crate::directs::OptionsDialog::open_intent_options(
                    self,
                    t,
                    crate::directs::OptionKind::Mcps,
                ),
            ));
        }
        if factory_protocol::models::task_model_editable(t)
            && server_supports(
                s,
                factory_protocol::models::INTENT_MODEL_SELECTION_CAPABILITY,
            )
            && item(ui, crate::tr!("Modell ändern"), offline).clicked()
        {
            self.dialog = Some(Dialog::SessionOptions(
                crate::directs::OptionsDialog::open_intent(self, t),
            ));
        }
        if t.status.permits("edit") && (draft || s.editable_tasks.contains_key(&t.id)) {
            let edit = item(ui, crate::tr!("Bearbeiten …"), offline);
            #[cfg(test)]
            ui.data_mut(|d| {
                d.insert_temp(egui::Id::new(("test-task-detail-edit", t.id)), edit.rect)
            });
            if edit.clicked() {
                self.edit_task(t.id);
            }
        }
        if draft {
            if self.settings.task_drafts.iter().any(|d| {
                d.server == self.server
                    && d.ticket == Some(t.id)
                    && d.queue_resolution
                        == Some(crate::persistence::DraftQueueResolution::Conflict)
            }) {
                let separate = item(ui, crate::tr!("Lokale Änderungen separat sichern"), None);
                #[cfg(test)]
                ui.data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new(("test-task-detail-separate", t.id)),
                        separate.rect,
                    )
                });
                if separate.clicked() {
                    self.separate_conflicting_draft(t.id);
                }
            }
            let queue = item(ui, crate::tr!("Einreihen"), offline);
            #[cfg(test)]
            ui.data_mut(|d| {
                d.insert_temp(egui::Id::new(("test-task-detail-queue", t.id)), queue.rect)
            });
            if queue.clicked() {
                self.detail = None;
                self.enqueue_draft(t.id);
            }
        } else if s.editable_tasks.contains_key(&t.id)
            && item(ui, crate::tr!("Aus der Queue nehmen"), offline).clicked()
        {
            self.take_out_of_queue(t.id);
        }

        let deletion = intent_deletion(s, t);
        let busy = self.intent_delete_blocker(t.id);
        let retryable = retryable_task(s, t);
        if retryable && item(ui, crate::tr!("Erneut einreihen"), busy).clicked() {
            self.requeue_task(t);
        }
        if t.status.permits("cancel") && server_supports(s, CANCEL_INTENT_CAPABILITY) {
            let state_path = format!("/v1/tickets/{}/cancel", t.id);
            let pending = s.draft_resets.iter().any(|r| r.ticket_id == t.id)
                || self
                    .settings
                    .pending
                    .iter()
                    .any(|r| r.server == self.server && r.path == state_path);
            if item(
                ui,
                crate::tr!("Intent abbrechen"),
                offline.or(design::pending(pending)),
            )
            .clicked()
            {
                self.confirm_intent_state(t, TicketState::Cancelled);
            }
        }
        if deletion.is_some()
            || retryable && task_command(s, t).is_some_and(|c| c.state == CommandState::Failed)
        {
            let delete = item(
                ui,
                crate::tr!("Intent löschen"),
                busy.or(design::incompatible(deletion.is_none())),
            );
            #[cfg(test)]
            ui.data_mut(|d| {
                d.insert_temp(
                    egui::Id::new(("test-task-detail-delete", t.id)),
                    delete.rect,
                )
            });
            if delete.clicked() {
                self.dialog = deletion.map(|mode| mode.confirmation(t));
            }
        }
    }

    pub(crate) fn intent_delete_blocker(&self, id: TicketId) -> Option<&'static str> {
        let path = format!("/v1/tasks/{id}");
        let pending = self.settings.pending.iter().any(|r| {
            r.server == self.server
                && match r.path.strip_prefix(&path) {
                    Some("/retry") => true,
                    Some("" | "/intent" | "/inactive") => r.method == "DELETE",
                    _ => false,
                }
        });
        design::offline(self.online).or(design::pending(pending))
    }

    pub(super) fn session_more_menu(
        &mut self,
        ui: &mut egui::Ui,
        index: usize,
        intent: Option<(&Snapshot, &Ticket)>,
        show_history: &mut bool,
    ) -> bool {
        let root = self.tabs[index].root;
        let project = self.tabs[index].project;
        if !self.session_shows_intent_details(index)
            && crate::project_agents::log_role(self, index).is_none()
        {
            let older_runs = |ui: &mut egui::Ui, pending: bool| {
                let item = session_menu_item(
                    ui,
                    crate::tr!("Ältere Läufe laden"),
                    pending.then_some(crate::tr!("Wird bereits geladen.")),
                );
                #[cfg(test)]
                ui.data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new("test-session-older-runs"),
                        (item.rect, item.enabled()),
                    )
                });
                item.clicked()
            };
            if let Some((id, before)) = self.tabs[index].intent.and_then(|id| {
                self.intent_context_next
                    .get(&id)
                    .map(|&before| (id, before))
            }) {
                if older_runs(ui, self.intent_context_pending.contains(&id)) {
                    self.intent_context_pending.insert(id);
                    self.backend.intent_context(id, Some(before));
                }
            } else if let Some(&before) = self.session_context_next.get(&root) {
                if older_runs(ui, self.session_context_loading.contains(&root)) {
                    self.session_context_loading.insert(root);
                    self.backend.session_context(root, Some(before));
                }
            }
        }
        let direct = self.tabs[index]
            .direct_id
            .and_then(|id| self.snapshot.as_ref()?.directs.iter().find(|d| d.id == id))
            .cloned();
        let initial = direct.as_ref().filter(|d| {
            d.selection.is_none() && d.state == factory_protocol::directs::DirectState::Open
        });
        let blocked = design::offline(self.online).or_else(|| {
            if initial.is_some() {
                None
            } else {
                design::incompatible(!self.snapshot.as_ref().is_some_and(|s| {
                    server_supports(s, factory_protocol::directs::SESSION_OPTIONS_CAPABILITY)
                }))
                .or(direct
                    .as_ref()
                    .is_some_and(|d| {
                        d.root_command_id.is_none()
                            || d.state != factory_protocol::directs::DirectState::Open
                    })
                    .then_some(crate::tr!(
                        "Für diese Ansicht können keine Session-Einstellungen gespeichert werden."
                    )))
            }
        });
        for kind in [
            crate::directs::OptionKind::Model,
            crate::directs::OptionKind::Mcps,
        ] {
            if matches!(kind, crate::directs::OptionKind::Mcps) && self.tabs[index].intent.is_some()
            {
                // Intent-wide preferences never target the currently visible run.
                continue;
            }
            let queued_intent_model = matches!(kind, crate::directs::OptionKind::Model)
                && self.tabs[index].intent.is_some_and(|id| {
                    self.snapshot.as_ref().is_some_and(|s| {
                        server_supports(
                            s,
                            factory_protocol::models::INTENT_MODEL_SELECTION_CAPABILITY,
                        ) && s
                            .tickets
                            .iter()
                            .find(|ticket| ticket.id == id)
                            .is_some_and(factory_protocol::models::task_model_editable)
                    })
                });
            if queued_intent_model {
                // The Intent actions below edit the queued selection, not the
                // unrelated Orchestrator session currently visible in this tab.
                continue;
            }
            if session_menu_item(ui, kind.title(), blocked).clicked() {
                self.dialog = Some(Dialog::SessionOptions(crate::directs::OptionsDialog::open(
                    self, index, initial, kind,
                )));
                return true;
            }
        }
        if let Some(direct) = direct {
            crate::directs::follow_up_menu(ui, self, index, &direct);
            if direct.state == factory_protocol::directs::DirectState::Archived {
                if !direct.release_agent {
                    let path = format!("/v1/directs/{}/archive", direct.id);
                    let blocked = design::offline(self.online)
                        .or(design::incompatible(!self.snapshot.as_ref().is_some_and(
                            |s| server_supports(s, factory_protocol::UNARCHIVE_CAPABILITY),
                        )))
                        .or(design::pending(
                            self.settings
                                .pending
                                .iter()
                                .any(|r| r.server == self.server && r.path == path),
                        ));
                    let item = session_menu_item(ui, crate::tr!("Aus Archiv holen"), blocked);
                    #[cfg(test)]
                    ui.data_mut(|d| d.insert_temp(egui::Id::new("test-chat-unarchive"), item.rect));
                    if item.clicked() {
                        self.write(
                            crate::tr!("Aus Archiv holen"),
                            "POST",
                            path,
                            json!(factory_protocol::directs::SetDirectArchived {
                                request_id: RequestId::new(),
                                archived: false
                            }),
                        );
                        return true;
                    }
                }
                if session_menu_item(
                    ui,
                    crate::tr!("Verknüpften Intent öffnen"),
                    design::offline(self.online),
                )
                .clicked()
                {
                    self.read(
                        crate::tr!("Verknüpften Intent öffnen"),
                        format!("/v1/directs/{}/result-intent", direct.id),
                    );
                }
                if let Some(merger) = direct.current_command_id.filter(|id| {
                    self.snapshot.as_ref().is_some_and(|s| {
                        s.commands.iter().any(|c| {
                            c.id == *id
                                && c.agent_spec
                                    .as_ref()
                                    .is_some_and(|spec| spec.role == MERGER_ROLE)
                        })
                    })
                }) {
                    if session_menu_item(ui, crate::tr!("Merger-Verlauf"), None).clicked() {
                        self.open_question_session(project, merger);
                        return true;
                    }
                }
            }
        }
        if let Some((s, ticket)) = intent {
            self.intent_dependency_menu(ui, s, ticket);
            if ticket.status != TicketState::Draft {
                let button = session_menu_item(ui, crate::tr!("Verlauf"), None);
                #[cfg(test)]
                ui.data_mut(|data| {
                    data.insert_temp(egui::Id::new("test-intent-history-button"), button.rect)
                });
                if button.clicked() {
                    *show_history = true;
                    ui.close();
                    return true;
                }
            }
            if let Some(target) = task_session_command(s, ticket).filter(|cmd| {
                ticket.status.is_discussion()
                    && cmd.session_root() != root
                    && cmd.agent_spec.as_ref().is_some_and(|spec| spec.discussion)
            }) {
                if session_menu_item(ui, crate::tr!("Aktuelle Diskussion öffnen"), None).clicked()
                {
                    self.open_question_session(project, target.session_root());
                    return true;
                }
            }
            let path = format!("/v1/tasks/{}/action", ticket.id);
            let pending = self.settings.pending.iter().any(|r| {
                r.server == self.server
                    && (r.path == path || r.path == format!("/v1/tasks/{}/retry", ticket.id))
            });
            let supported = server_supports(s, INTENT_ACTION_CAPABILITY);
            let base = design::offline(self.online)
                .or(design::incompatible(!supported))
                .or(design::pending(pending));
            ui.separator();
            if IntentAction::Unarchive.permitted_by(ticket.status) {
                let action = if self.kept_active_intents.get(&ticket.id) == Some(&ticket.revision) {
                    IntentAction::Archive
                } else {
                    IntentAction::Unarchive
                };
                let label = intent_action_label(action);
                let item = session_menu_item(
                    ui,
                    label,
                    base.or(design::incompatible(!server_supports(
                        s,
                        factory_protocol::UNARCHIVE_CAPABILITY,
                    ))),
                );
                #[cfg(test)]
                ui.data_mut(|d| {
                    d.insert_temp(egui::Id::new("test-intent-archive-toggle"), item.rect)
                });
                if item.clicked() {
                    self.write(
                        label,
                        "POST",
                        path,
                        json!(RunIntentAction {
                            request_id: RequestId::new(),
                            expected_revision: ticket.revision,
                            action,
                        }),
                    );
                    return true;
                }
            }
            if let Some(revision) = self
                .offline_restart_revisions
                .get(&ticket.id)
                .copied()
                .filter(|revision| {
                    s.tickets
                        .iter()
                        .any(|row| row.id == ticket.id && row.revision == *revision)
                })
            {
                let item = session_menu_item(
                    ui,
                    crate::tr!("Auf anderem Runner neu starten …"),
                    design::offline(self.online),
                );
                #[cfg(test)]
                ui.data_mut(|data| {
                    data.insert_temp(egui::Id::new("test-session-offline-restart"), item.rect)
                });
                if item.clicked() {
                    self.dialog = Some(Dialog::RestartOfflineIntent {
                        ticket: ticket.id,
                        revision,
                        summary: crate::tr!("Der ursprüngliche Runner ist offline.").into(),
                    });
                    return true;
                }
            }
            let problems: Vec<_> = active_intent_problems(s, ticket.project_id)
                .filter(|(_, row)| row.id == ticket.id)
                .collect();
            if problems.is_empty() {
                self.intent_management_actions(ui, s, ticket, true);
            } else {
                self.intent_problems(ui, s, problems);
            }
            for action in [
                IntentAction::Requeue,
                IntentAction::Implement,
                IntentAction::Validate,
                IntentAction::Merge,
            ] {
                // Use the dedicated discussion handoff to preserve discussion history.
                if action == IntentAction::Implement
                    && ticket.status.is_discussion()
                    && server_supports(s, DISCUSSION_CAPABILITY)
                {
                    continue;
                }
                let blocked = base.or_else(|| intent_action_blocker(s, ticket, action));
                let item =
                    session_menu_item(ui, &format!("{} …", intent_action_label(action)), blocked);
                #[cfg(test)]
                ui.data_mut(|data| {
                    data.insert_temp(
                        egui::Id::new(("test-session-intent-action", action as u8)),
                        (item.rect, item.enabled()),
                    )
                });
                if item.clicked() {
                    let help = match action {
                        IntentAction::Requeue => crate::tr!("Der Intent wird erneut dem Orchestrator vorgelegt. Bisherige Sessions und Arbeitsstände bleiben erhalten."),
                        IntentAction::Implement => crate::tr!("Der Implementer erhält einen neuen Auftrag mit Vorrang, ohne erneute Orchestrierung. Bisherige Arbeitsstände bleiben erhalten; Runner und Projektvorgaben gelten weiterhin."),
                        IntentAction::Validate => crate::tr!("Der Reviewer prüft den gespeicherten Arbeitsstand erneut. Ein früheres Review wird dafür nicht übernommen."),
                        IntentAction::Merge => crate::tr!("Deine Bestätigung ersetzt die Reviewer-Freigabe für diesen Git-Snapshot. Der Merger übernimmt ihn in den Zielbranch, sobald die Git-Prüfungen erfolgreich sind."),
                        IntentAction::Accept | IntentAction::Archive | IntentAction::Unarchive => unreachable!("not a work action"),
                    };
                    let title = if action != IntentAction::Merge || ticket.key.is_empty() {
                        intent_action_label(action).to_owned()
                    } else {
                        format!("{} · {}", intent_action_label(action), ticket.key)
                    };
                    self.dialog = Some(Dialog::form(
                        &title,
                        &format!(
                            "{}\n{help}",
                            design::elide(
                                &task_intent_text(ticket)
                                    .split_whitespace()
                                    .collect::<Vec<_>>()
                                    .join(" "),
                                80
                            )
                        ),
                        "POST",
                        path.clone(),
                        json!(RunIntentAction {
                            request_id: RequestId::new(),
                            expected_revision: ticket.revision,
                            action,
                        }),
                    ));
                }
            }
        }
        let manual = self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.manual_sessions.contains(&root));
        let discussion = manual.then(|| self.discussion_ticket(root)).flatten();
        if let Some(ticket) = discussion {
            if intent.is_some() {
                ui.separator();
            }
            self.discussion_menu_actions(ui, root, ticket);
        }
        false
    }
}
