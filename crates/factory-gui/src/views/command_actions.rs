use super::*;

impl App {
    pub(super) fn discussion_ready(&self, root: CommandId) -> bool {
        self.manual_session_idle(root)
            && self.discussion_ticket(root).is_some_and(|id| {
                self.snapshot.as_ref().is_some_and(|s| {
                    s.tickets.iter().any(|t| {
                        t.id == id && t.status.permits("implement") && t.status.permits("close")
                    })
                })
            })
    }

    pub(crate) fn discussion_blocker(
        &self,
        root: CommandId,
        ticket: TicketId,
    ) -> Option<&'static str> {
        let path = format!("/v1/tasks/{ticket}/discussion");
        let pending = self
            .settings
            .pending
            .iter()
            .any(|r| r.server == self.server && r.path == path);
        design::offline(self.online)
            .or(design::pending(pending))
            .or_else(|| {
                self.snapshot.as_ref().and_then(|s| {
                    (!server_supports(s, INTENT_STATE_CAPABILITY)).then_some(crate::tr!(
                        "Aktualisiere den Factory-Server für eindeutige Intent-Zustände."
                    ))
                })
            })
            .or_else(|| {
                self.snapshot
                    .as_ref()
                    .and_then(|s| s.tickets.iter().find(|t| t.id == ticket))
                    .filter(|t| {
                        !DiscussionAction::Implement.permitted_by(t.status)
                            || !DiscussionAction::Close.permitted_by(t.status)
                    })
                    .map(|t| {
                        if t.status.permits("answer") {
                            crate::tr!("Beantworte zuerst die offene Frage in dieser Session.")
                        } else {
                            crate::tr!(
                                "Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt."
                            )
                        }
                    })
            })
            .or((!self.discussion_ready(root)).then_some(crate::tr!(
                "Warte, bis ein OpenCode-Prompt erfolgreich abgeschlossen ist."
            )))
            .or_else(|| {
                self.session_prompts
                    .get(&root)
                    .filter(|p| {
                        !p.draft.prompt.trim().is_empty()
                            || !p.draft.images.is_empty()
                            || !p.draft.files.is_empty()
                    })
                    .map(|_| crate::tr!("Sende deinen Entwurf zuerst oder leere das Eingabefeld."))
            })
    }

    pub(super) fn discussion_menu_actions(
        &mut self,
        ui: &mut egui::Ui,
        root: CommandId,
        ticket: TicketId,
    ) {
        let blocked = self.discussion_blocker(root, ticket);
        for (label, action) in [
            (
                crate::tr!("Umsetzung einreihen"),
                DiscussionAction::Implement,
            ),
            (
                crate::tr!("Ohne Umsetzung abschließen"),
                DiscussionAction::Close,
            ),
        ] {
            let response = session_menu_item(ui, label, blocked);
            #[cfg(test)]
            ui.data_mut(|data| {
                data.insert_temp(
                    egui::Id::new((
                        "test-discussion-action",
                        matches!(action, DiscussionAction::Implement),
                    )),
                    (response.rect, response.enabled()),
                )
            });
            if response.clicked() {
                self.set_discussion_exit(root, ticket, label, action);
            }
        }
    }

    pub(super) fn discussion_ticket(&self, root: CommandId) -> Option<TicketId> {
        let s = self.snapshot.as_ref()?;
        if !server_supports(s, DISCUSSION_CAPABILITY) {
            return None;
        }
        s.tickets
            .iter()
            .filter(|ticket| ticket.status.is_discussion() && !ticket.status.completed())
            .find(|ticket| {
                ticket.execution_command.is_some_and(|id| {
                    s.commands.iter().any(|c| {
                        c.id == id
                            && c.session_root() == root
                            && c.agent_spec.as_ref().is_some_and(|spec| spec.discussion)
                    })
                })
            })
            .map(|ticket| ticket.id)
    }

    pub(crate) fn completed_prompt_ticket(&self, root: CommandId) -> Option<(TicketId, bool)> {
        let s = self.snapshot.as_ref()?;
        let tab = self.tabs.iter().find(|tab| tab.root == root);
        let intent = tab.and_then(|tab| tab.intent);
        s.tickets
            .iter()
            .filter(|t| intent.is_none_or(|id| t.id == id))
            .find_map(|ticket| {
                if ticket.status == TicketState::DiscussionClosed
                    && (intent == Some(ticket.id)
                        || task_session_command(s, ticket)
                            .is_some_and(|c| c.session_root() == root))
                {
                    return Some((ticket.id, false));
                }
                let shown = viewed_execution(s, root, tab.and_then(|tab| tab.selected_execution))?;
                (ticket.status.permits("implementation_prompt")
                    && is_implementer(shown)
                    && shown
                        .agent_spec
                        .as_ref()
                        .is_some_and(|spec| !spec.discussion && !spec.read_only)
                    && (intent == Some(ticket.id)
                        || intent_runs(s, ticket).iter().any(|c| c.id == shown.id)
                        || task_session_command(s, ticket)
                            .is_some_and(|c| c.session_root() == root)))
                .then_some((ticket.id, true))
            })
    }

    pub(crate) fn queued_session_entries(
        &self,
        index: usize,
    ) -> Vec<(conversation::SubmittedPrompt, egui::Color32)> {
        let tab = &self.tabs[index];
        let root = tab.root;
        let archived: std::collections::BTreeSet<_> = tab
            .archives
            .values()
            .flatten()
            .filter_map(|entry| entry.message["id"].as_str())
            .collect();
        let mut rows = BTreeMap::new();
        let mut seen = std::collections::BTreeSet::new();
        let mut add_ticket = |request, ticket: &Ticket| {
            if ticket.requested_session != Some(root)
                || ticket.status == TicketState::Draft
                || !seen.insert(request)
            {
                return;
            }
            let id = ticket
                .execution_command
                .map(agent_message_id)
                .unwrap_or_else(|| format!("queued/{request}"));
            if !archived.contains(id.as_str()) {
                let failed = ticket.status == TicketState::Cancelled
                    || ticket.execution_command.is_some_and(|id| {
                        self.snapshot.as_ref().is_some_and(|s| {
                            s.commands
                                .iter()
                                .any(|c| c.id == id && c.state == CommandState::Failed)
                        })
                    });
                rows.insert(
                    request,
                    (
                        conversation::SubmittedPrompt::from_inputs(
                            ticket.prompt.as_deref().unwrap_or_default(),
                            &ticket.images,
                            &ticket.files,
                        )
                        .with_image_namespace(("session-input", request)),
                        if failed {
                            RED
                        } else {
                            conversation::PENDING_PROMPT_MARKER
                        },
                    ),
                );
            }
        };
        if let Some(snapshot) = &self.snapshot {
            for ticket in &snapshot.tickets {
                if let Some(request) = ticket.session_prompt_request {
                    add_ticket(request, ticket);
                }
            }
        }
        for (&request, ticket) in &self.confirmed_session_prompts {
            add_ticket(request, ticket);
        }
        let path = format!("/v1/commands/{root}/prompt");
        for pending in &self.settings.pending {
            if pending.server != self.server || pending.path != path {
                continue;
            }
            let Ok(request) =
                serde_json::from_value::<RequestId>(pending.body["request_id"].clone())
            else {
                continue;
            };
            if seen.insert(request) {
                if let Some(prompt) = conversation::SubmittedPrompt::from_request(&pending.body) {
                    rows.insert(request, (prompt, conversation::PENDING_PROMPT_MARKER));
                }
            }
        }
        let mut result = rows.into_values().collect::<Vec<_>>();
        if let Some(snapshot) = &self.snapshot {
            for cmd in snapshot.commands.iter().filter(|cmd| {
                cmd.session_root() == root
                    && matches!(cmd.state, CommandState::Pending | CommandState::Accepted)
            }) {
                let Some(spec) = cmd.agent_spec.as_ref().filter(|spec| {
                    spec.manual_turn
                        || (tab.direct_id.is_some()
                            && factory_protocol::directs::is_manual_role(&spec.role))
                }) else {
                    continue;
                };
                let id = agent_message_id(cmd.id);
                if !archived.contains(id.as_str()) {
                    let marker = if tab.direct_id.is_some()
                        && (crate::directs::prompt_received(cmd)
                            || tab
                                .direct_id
                                .and_then(|id| snapshot.directs.iter().find(|d| d.id == id))
                                .is_some_and(|d| d.current_command_id == Some(cmd.id))
                                && crate::tab_activity::session(self, index)
                                    == Some(
                                        factory_protocol::desktop_reads::TabSessionStatus::Working,
                                    ))
                    {
                        BLUE
                    } else {
                        conversation::PENDING_PROMPT_MARKER
                    };
                    result.push((
                        conversation::SubmittedPrompt::from_agent(spec)
                            .with_image_namespace(("command", cmd.id)),
                        marker,
                    ));
                }
            }
        }
        result
    }

    pub(super) fn confirm_close_session(&mut self, c: &RunnerCommand, w: &Workstream) {
        self.dialog = Some(Dialog::form(crate::tr!("Session schließen"), crate::tr!("Eine geschlossene Session steht nicht mehr für neue Folgeaufgaben zur Verfügung. Vorher laufende Arbeit und Fragen prüfen."), "POST", format!("/v1/commands/{}/closure", c.id), json!(CloseSession { request_id: RequestId::new(), expected_stream_revision: w.revision, reason: String::new() })));
    }

    pub(in super::super) fn command_menu(&mut self, ui: &mut egui::Ui, c: &RunnerCommand) {
        let Some(s) = self.snapshot.clone() else {
            return;
        };
        let Some(w) = s.streams.iter().find(|w| w.id == c.stream_id) else {
            return;
        };
        if c.kind == CommandKind::RunAgent
            && ui
                .button(crate::tr!("Vollständiges Sessionarchiv exportieren …"))
                .clicked()
        {
            let commands = s
                .commands
                .iter()
                .filter(|command| {
                    command.kind == CommandKind::RunAgent
                        && command.session_root() == c.session_root()
                })
                .map(|command| command.id)
                .collect();
            self.backend.export_archive(commands);
            ui.close();
        }
        if c.runner_id.to_string() == FACTORY_EXECUTOR_ID {
            return;
        }
        for (label, operation) in [
            (
                crate::tr!("Modell-/Provider-Bereitschaft prüfen …"),
                "readiness",
            ),
            (crate::tr!("Repository-Refs abrufen …"), "fetch"),
            (
                crate::tr!("Geprüftes Ergebnis veröffentlichen …"),
                "publish",
            ),
        ] {
            if ui.button(label).clicked() {
                let remote = s
                    .runners
                    .iter()
                    .find(|r| r.id == c.runner_id)
                    .is_some_and(|r| r.location == RunnerLocation::Server);
                let profile = c
                    .agent_spec
                    .as_ref()
                    .map(|a| a.profile.clone())
                    .unwrap_or_else(|| {
                        self.project()
                            .map_or_else(ExecutionProfile::default, |p| p.profile.clone())
                    });
                self.dialog = Some(Dialog::form(label, crate::tr!("Nichtinteraktiver Runner-Helfer. Transport ausdrücklich wählen; SSH erfordert das lokale Runnerprofil. Journal-/Konfigurationspfade gelten auf dem ausführenden Host. Es wird keine OpenCode-TUI gestartet."), "RUNNER_HELPER", format!("runner-helper/{}/{}", c.runner_id, c.id), json!({"request_id":RequestId::new(),"operation":operation,"transport":if remote {"ssh"} else {"local"},"runner_id":c.runner_id,"command_id":c.id,"server":self.server,"journal":"","opencode_registration":"","hosting_config":"","token_file":"","provider_id":profile.provider_id,"model_id":profile.model_id})));
                ui.close();
            }
        }
        for (label, kind) in [
            (
                crate::tr!("Arbeitsbereich vorbereiten …"),
                CommandKind::PrepareWorkspace,
            ),
            (
                crate::tr!("OpenCode-Bereitschaft prüfen …"),
                CommandKind::CheckOpenCode,
            ),
        ] {
            if ui.button(label).clicked() {
                self.dialog = Some(Dialog::form(label, crate::tr!("Neuen technischen Auftrag an den zugeordneten Runner senden. Bestehende Aufträge werden nicht dupliziert."), "POST", format!("/v1/streams/{}/commands", w.id), json!(EnqueueCommand { request_id: RequestId::new(), expected_revision: w.revision, kind, prompt: None })));
                ui.close();
            }
        }
        if let Some(control) = s.controls.iter().find(|v| v.stream_id == w.id) {
            if let Some(proof) = &control.proof {
                if ui
                    .button(crate::tr!(
                        "Angeforderte Container-Steuerung erneut versuchen …"
                    ))
                    .clicked()
                {
                    self.dialog = Some(Dialog::form(crate::tr!("Container-Steuerung abgleichen"), crate::tr!("Den angeforderten Schritt für denselben Container erneut versuchen und danach seinen Zustand lesen; keine andere Ausführung starten."), "POST", format!("/v1/streams/{}/control/retry", w.id), json!(RetryControl { request_id: RequestId::new(), expected_revision: w.revision, previous_request: control.request_id, expected_proof: proof.clone(), reason: String::new() })));
                    ui.close();
                }
            }
        }
        if ui.button(crate::tr!("Arbeitsbereich-Metadaten")).clicked() {
            self.read(
                crate::tr!("Arbeitsbereiche"),
                format!("/v1/desktop/sessions/{}/context", c.session_root()),
            );
            ui.close();
        }
        for (label, action) in [
            (
                crate::tr!("Arbeitsbereich pausieren …"),
                ControlAction::Pause,
            ),
            (
                crate::tr!("Arbeitsbereich fortsetzen …"),
                ControlAction::Resume,
            ),
        ] {
            if ui.button(label).clicked() {
                self.dialog = Some(Dialog::form(label, crate::tr!("Pause und Fortsetzung sind asynchron. Ein unbestätigter Stopp ist kein Nachweis gestoppter Hintergrundprozesse."), "POST", format!("/v1/streams/{}/control", w.id), json!(SetControl { request_id: RequestId::new(), expected_revision: w.revision, action })));
                ui.close();
            }
        }
        if ui.button(crate::tr!("Session schließen …")).clicked() {
            self.confirm_close_session(c, w);
            ui.close();
        }
        if ui.button(crate::tr!("Compaction anfordern …")).clicked() {
            self.dialog = Some(Dialog::form(crate::tr!("Session komprimieren"), crate::tr!("Die vorhandene Sessionpflege verwenden; Verlauf bleibt im Factory-Archiv zugänglich."), "POST", format!("/v1/commands/{}/compaction", c.id), json!(RequestCompaction { request_id: RequestId::new(), expected_stream_revision: w.revision, reason: String::new() })));
            ui.close();
        }
        if ui.button(crate::tr!("Checkpoint erstellen …")).clicked() {
            self.dialog = Some(Dialog::form(
                crate::tr!("Checkpoint erstellen"),
                crate::tr!("Der Runner erstellt einen Git-Snapshot nach den vorhandenen Sicherheitsprüfungen."),
                "POST",
                format!("/v1/streams/{}/commands", w.id),
                json!(EnqueueCommand {
                    request_id: RequestId::new(),
                    expected_revision: w.revision,
                    kind: CommandKind::Checkpoint,
                    prompt: None
                }),
            ));
            ui.close();
        }
        if ui.button(crate::tr!("Ergebnis-Review …")).clicked() {
            self.dialog = Some(Dialog::form(crate::tr!("Ergebnis prüfen"), crate::tr!("Checkpoint und erwarteten Zielcommit ausdrücklich auswählen. Der Runner muss Review unterstützen."), "POST", format!("/v1/streams/{}/review", w.id), json!(RequestReview { request_id: RequestId::new(), expected_revision: w.revision, checkpoint_command: c.id, expected_target_commit: String::new() })));
            ui.close();
        }
        if ui.button(crate::tr!("Review integrieren …")).clicked() {
            self.dialog = Some(Dialog::form(crate::tr!("Review integrieren"), crate::tr!("Nur einen erfolgreich geprüften Reviewkandidaten integrieren. Git-CAS schützt vor verändertem Zielstand."), "POST", format!("/v1/streams/{}/integrate", w.id), json!(RequestIntegration { request_id: RequestId::new(), expected_revision: w.revision, review_command: c.id })));
            ui.close();
        }
        if ui
            .button(crate::tr!("Checkpoint an Runner übergeben …"))
            .clicked()
        {
            self.dialog = Some(Dialog::form(crate::tr!("Arbeitsbereich übergeben"), crate::tr!("Checkpoint und Zielrunner prüfen. Ownership wird revisionsgeschützt übertragen; keine unbestätigte laufende Ausführung übergehen."), "POST", format!("/v1/streams/{}/handoff", w.id), json!(HandoffStream { request_id: RequestId::new(), expected_revision: w.revision, checkpoint_command: c.id, target_runner: c.runner_id, reason: String::new() })));
            ui.close();
        }
        if ui
            .button(crate::tr!("Supervisor-Einstellungen …"))
            .clicked()
        {
            if let Some(p) = command_project(&s, c) {
                let mut settings = crate::project_settings::ProjectSettings::new(p);
                settings.selected = crate::project_settings::ProjectSection::Supervisor;
                self.dialog = Some(Dialog::ProjectSettings(Box::new(settings)));
            }
            ui.close();
        }
        if ui
            .button(crate::tr!("Runtime-/Beendigungszustand"))
            .clicked()
        {
            self.read(
                crate::tr!("Runtime-Beendigung"),
                format!("/v1/commands/{}/termination", c.id),
            );
            ui.close();
        }
        if ui
            .button(crate::tr!("Runtime-Identität / gezielt beenden …"))
            .clicked()
        {
            self.read(
                crate::tr!("Bestätigte Runtime-Identität"),
                format!("/v1/commands/{}/runtime-binding", c.id),
            );
            ui.close();
        }
        if ui.button(crate::tr!("Archivdateien")).clicked() {
            self.read(
                crate::tr!("Dateiarchiv"),
                format!("/v1/commands/{}/files", c.id),
            );
            ui.close();
        }
    }
}
