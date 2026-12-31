use crate::{
    app::{App, AMBER, BLUE, GREEN, MUTED, PURPLE, RED},
    design,
    dialogs::{Dialog, TaskDialog},
    model::*,
};
use factory_core::*;
use factory_protocol::desktop_reads::{self, DirectsAttention, NavigationCounts};
use factory_protocol::{directs::*, models::ModelSelection, AnswerQuestion, Snapshot};
use serde_json::{json, Value};
mod intent_options;

#[derive(Default)]
pub(crate) struct Options {
    runner: Option<RunnerId>,
    pub(crate) model: Option<ModelSelection>,
    pub(crate) reasoning: Reasoning,
    pub(crate) mcps: Option<Vec<String>>,
}

fn pending(app: &App, path: &str) -> bool {
    app.settings
        .pending
        .iter()
        .any(|r| r.server == app.server && r.path == path)
}

pub(crate) fn create_blocked(app: &App, s: &Snapshot) -> Option<&'static str> {
    design::offline(app.online)
        .or(design::incompatible(!server_supports(s, CAPABILITY)))
        .or(design::pending(pending(app, "/v1/directs")))
}

pub(crate) fn create(app: &mut App, project: ProjectId) {
    let request = app.write(
        crate::tr!("Neuer Chat"),
        "POST",
        "/v1/directs".into(),
        json!(CreateDirect {
            request_id: RequestId::new(),
            project_id: project,
        }),
    );
    app.chat_creation = Some((request, app.active_tab, app.page()));
}

pub(crate) fn create_with_prompt(app: &mut App, project: ProjectId, prompt: String) {
    app.settings
        .pending_chat_prompts
        .insert(app.next_request, prompt);
    create(app, project);
}

pub(crate) fn seed_created_chat(app: &mut App, request: u64, server: &str, direct: &Direct) {
    let Some(prompt) = app.settings.pending_chat_prompts.remove(&request) else {
        return;
    };
    let Dialog::Task(mut composer) = Dialog::task(server.to_owned(), direct.project_id, None)
    else {
        unreachable!()
    };
    composer.draft.requested_session = Some(direct.id);
    composer.draft.prompt = prompt;
    app.settings
        .session_prompts
        .push(crate::persistence::SessionPromptDraft {
            id: composer.id,
            draft: composer.draft.clone(),
        });
    app.settings_dirty = true;
}

fn has_chat_input(app: &App, server: &str, id: CommandId) -> bool {
    let has_content = |draft: &crate::persistence::TaskDraft| {
        !draft.prompt.is_empty() || !draft.images.is_empty() || !draft.files.is_empty()
    };
    app.session_prompts
        .get(&id)
        .is_some_and(|composer| has_content(&composer.draft))
        || app.settings.session_prompts.iter().any(|saved| {
            saved.draft.server == server
                && saved.draft.requested_session == Some(id)
                && has_content(&saved.draft)
        })
        || app.settings.pending.iter().any(|request| {
            request.server == server && request.path.starts_with(&format!("/v1/directs/{id}/"))
        })
}

/// Navigation, not a read request, owns removal of an untouched chat.
pub(crate) fn leave_unused_chat(app: &mut App) {
    let active_id = app
        .active_tab
        .checked_sub(1)
        .and_then(|i| app.tabs.get(i))
        .and_then(|tab| tab.direct_id);
    let active = active_id
        .and_then(|id| {
            app.snapshot
                .as_ref()
                .and_then(|s| s.directs.iter().find(|d| d.id == id))
                .or_else(|| {
                    app.last_chat
                        .as_ref()
                        .filter(|(server, direct, _)| *server == app.server && direct.id == id)
                        .map(|(_, direct, _)| direct)
                })
        })
        .cloned();
    if let Some((server, previous, had_input)) = app.last_chat.take() {
        if active.as_ref().map(|d| d.id) != Some(previous.id) && server == app.server {
            let latest = app
                .snapshot
                .as_ref()
                .and_then(|s| s.directs.iter().find(|d| d.id == previous.id))
                .unwrap_or(&previous);
            let latest = latest.clone();
            if !had_input {
                discard_unused_chat(app, &latest);
            }
        }
    }
    app.last_chat = active.map(|direct| {
        let input = has_chat_input(app, &app.server, direct.id);
        (app.server.clone(), direct, input)
    });
}

pub(crate) fn discard_unused_chat(app: &mut App, direct: &Direct) {
    if direct.is_unused()
        && !lifecycle_pending(app, direct)
        && !has_chat_input(app, &app.server, direct.id)
        && app
            .snapshot
            .as_ref()
            .is_some_and(|s| server_supports(s, EMPTY_DELETE_CAPABILITY))
    {
        app.write(
            crate::tr!("Leeren Chat löschen"),
            "DELETE",
            format!("/v1/directs/{}", direct.id),
            json!(DeleteDirect {
                request_id: RequestId::new(),
                only_if_empty: true
            }),
        );
    }
}

pub(crate) fn leave_current_chat(app: &mut App) {
    leave_unused_chat(app);
    if let Some((server, direct, had_input)) = app.last_chat.take() {
        if server == app.server && !had_input {
            discard_unused_chat(app, &direct);
        }
    }
}

pub(crate) fn title(s: &Snapshot, direct: &Direct) -> String {
    let title = card_title(s, direct);
    if direct.release_agent {
        return title.to_owned();
    }
    direct
        .reference
        .as_ref()
        .filter(|reference| !reference.trim().is_empty())
        .map_or_else(
            || title.to_owned(),
            |reference| format!("{title}: {reference}"),
        )
}

pub(crate) fn card_title<'a>(s: &'a Snapshot, direct: &Direct) -> &'a str {
    if direct.release_agent {
        return crate::tr!("Projekt-Engineer");
    }
    direct
        .root_command_id
        .and_then(|root| {
            s.session_titles
                .get(&agent_session_id(root))
                .map(|title| title.trim())
                .filter(|title| !title.is_empty() && *title != format!("Factory {root}"))
        })
        .unwrap_or(crate::tr!("Chat"))
}

mod activity;
pub(crate) use activity::{
    activity, input_status, navigation_badges, navigation_indicator, prompt_received, runner_wait,
    status,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Action {
    FollowUp,
    Release,
}

impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::FollowUp => crate::tr!("Folge-Intent erstellen …"),
            Self::Release => crate::tr!("Release vorbereiten"),
        }
    }
}

pub(crate) fn startup_label(command: &RunnerCommand) -> Option<String> {
    let progress = command
        .agent_progress
        .as_ref()
        .filter(|p| command.state == CommandState::Accepted && p.phase == AgentPhase::Starting)?;
    if let Some((step, detail)) = startup_step(Some(progress)) {
        return Some(
            match step {
                "clone" => crate::tr!("Klone Repository"),
                "fetch" => crate::tr!("Aktualisiere Git-Stand"),
                "init_repository" => crate::tr!("Initialisiere Repository"),
                "worktree" => crate::tr!("Lege Worktree an"),
                "harness" => crate::tr!("Richte OpenCode-Konfiguration ein"),
                "runner" => crate::tr!("Warte auf Runner"),
                "opencode" => crate::tr!("Prüfe OpenCode"),
                "opencode_retry" => crate::tr!("OpenCode nicht erreichbar – erneuter Versuch"),
                "session" => crate::tr!("Erstelle Session"),
                "send" => crate::tr!("Sende Prompt an OpenCode"),
                "mcp" => return Some(crate::tr!("Verbinde MCP: {}", detail)),
                "mcp_wait" => return Some(crate::tr!("Warte auf MCP: {}", detail)),
                _ => return Some(progress.summary.clone()),
            }
            .into(),
        );
    }
    let summary = progress.summary.as_str();
    if let Some(name) = summary.strip_prefix("Wartet auf MCP: ") {
        return Some(crate::tr!("Warte auf MCP: {}", name));
    }
    (!summary.trim().is_empty()).then(|| summary.to_owned())
}

mod follow_up;
#[cfg(test)]
use follow_up::open_follow_up;
pub(crate) use follow_up::{
    accepts_actions, action_link, answer_id, confirmed_follow_up, follow_up_menu, intent_link,
    suggestion,
};
mod choices;
use choices::initial_choices;
pub(crate) use choices::show_initial_choices;
pub(crate) fn durable_prompt_queue(s: &Snapshot, direct: &Direct) -> bool {
    direct.state != DirectState::Archived
        && server_supports(
            s,
            if direct.release_agent {
                factory_protocol::releases::ENGINEER_PROMPT_QUEUE_CAPABILITY
            } else {
                PROMPT_QUEUE_CAPABILITY
            },
        )
}

fn lifecycle_pending(app: &App, direct: &Direct) -> bool {
    let path = format!("/v1/directs/{}", direct.id);
    pending(app, &path)
        || pending(app, &format!("{path}/archive"))
        || pending(app, &format!("{path}/prompt"))
        || direct
            .root_command_id
            .is_some_and(|root| pending(app, &format!("/v1/commands/{root}/queued-prompt")))
}

fn lifecycle_blocker(
    app: &App,
    s: &Snapshot,
    direct: &Direct,
    capability: &str,
) -> Option<&'static str> {
    // Scoped reads need not contain the current command. Lifecycle writes are
    // checked transactionally by the server; a missing cached row is not work.
    design::offline(app.online)
        .or(design::incompatible(!server_supports(s, capability)))
        .or(design::pending(lifecycle_pending(app, direct)))
}

pub(crate) fn delete_blocker(app: &App, s: &Snapshot, direct: &Direct) -> Option<&'static str> {
    lifecycle_blocker(app, s, direct, DELETE_CAPABILITY)
}

pub(crate) fn archive_blocker(app: &App, s: &Snapshot, direct: &Direct) -> Option<&'static str> {
    (direct.state == DirectState::Archived)
        .then_some(crate::tr!("Archiviert"))
        .or_else(|| lifecycle_blocker(app, s, direct, ARCHIVE_CAPABILITY))
}

pub(crate) fn confirm_archive(app: &mut App, direct: &Direct) {
    confirm_archive_id(app, direct.id);
}

pub(crate) fn confirm_archive_id(app: &mut App, id: CommandId) {
    app.dialog = Some(Dialog::form(crate::tr!("Chat archivieren"),
        crate::tr!("Diesen Chat archivieren? Verlauf und Arbeitsdateien bleiben erhalten. Die Session ist danach schreibgeschützt."),
        "POST",format!("/v1/directs/{id}/archive"),json!(SetDirectArchived {request_id:RequestId::new(), archived:true})));
}

pub(crate) fn confirm_delete(app: &mut App, direct: &Direct) {
    app.dialog = Some(Dialog::form(
        crate::tr!("Chat löschen"),
        crate::tr!(
            "Diesen Chat löschen? Der OpenCode-Verlauf und die Arbeitsdateien bleiben erhalten."
        ),
        "DELETE",
        format!("/v1/directs/{}", direct.id),
        json!(DeleteDirect {
            request_id: RequestId::new(),
            only_if_empty: false
        }),
    ));
}

#[derive(Clone, Copy)]
pub(crate) enum OptionKind {
    Model,
    Mcps,
}

impl OptionKind {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Model => crate::tr!("Modell ändern"),
            Self::Mcps => crate::tr!("MCPs ändern"),
        }
    }
}

pub(crate) struct OptionsDialog {
    pub(crate) kind: OptionKind,
    project: ProjectId,
    initial: Option<CommandId>,
    intent: Option<(TicketId, Revision)>,
    root: CommandId,
    read: Option<u64>,
    write: Option<u64>,
    mcp_check: Option<u64>,
    loaded: bool,
    mcp_editable: bool,
    model: Option<ModelSelection>,
    reasoning: Reasoning,
    mcps: Option<Vec<String>>,
    error: Option<String>,
}

impl OptionsDialog {
    pub(crate) fn open(
        app: &mut App,
        index: usize,
        initial: Option<&Direct>,
        kind: OptionKind,
    ) -> Self {
        let tab = &app.tabs[index];
        let mut dialog = Self {
            kind,
            project: tab.project,
            initial: initial.map(|d| d.id),
            intent: None,
            root: initial.map_or(tab.root, |d| d.root_command_id.unwrap_or(tab.root)),
            read: None,
            write: None,
            mcp_check: None,
            loaded: initial.is_some(),
            mcp_editable: true,
            model: tab.direct_options.model.clone(),
            reasoning: tab.direct_options.reasoning.clone(),
            mcps: tab.direct_options.mcps.clone(),
            error: None,
        };
        if initial.is_none() {
            if let Some(root) = tab.direct_id.and_then(|id| {
                app.snapshot
                    .as_ref()?
                    .directs
                    .iter()
                    .find(|d| d.id == id)?
                    .root_command_id
            }) {
                dialog.root = root;
            }
            app.read(kind.title(), dialog.path());
            if let Some(Dialog::Read { request, .. }) = app.dialog.take() {
                dialog.read = Some(request);
            }
        }
        dialog
    }

    fn path(&self) -> String {
        if let Some((id, _)) = self.intent {
            return format!("/v1/tasks/{id}/models");
        }
        format!("/v1/commands/{}/session-options", self.root)
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, app: &mut App, height: f32) -> bool {
        let mut checked = false;
        if let Some(result) = self.mcp_check.and_then(|id| app.responses.remove(&id)) {
            self.mcp_check = None;
            match result.ok().and_then(|v| {
                serde_json::from_value::<factory_protocol::mcp::ProjectLocalMcps>(v).ok()
            }) {
                Some(grants) => {
                    crate::mcp_settings::receive_project(app, self.project, grants);
                    checked = true;
                }
                None => {
                    self.error =
                        Some(crate::tr!("MCP-Einstellungen konnten nicht geladen werden.").into())
                }
            }
        }
        if let Some(result) = self.read.and_then(|id| app.responses.get(&id)) {
            self.read = None;
            match result
                .as_ref()
                .ok()
                .and_then(|value| self.receive_options(value.clone()))
            {
                Some(options) => {
                    self.loaded = true;
                    self.mcp_editable = options.mcp_editable;
                    self.model = Some(options.model);
                    self.reasoning = options.reasoning;
                    self.mcps = Some(options.optional_mcps);
                }
                None => {
                    self.error = Some(
                        result
                            .as_ref()
                            .err()
                            .map(|error| error.message.clone())
                            .unwrap_or_else(|| {
                                crate::tr!("Diese Session kann keine neuen Einstellungen annehmen.")
                                    .into()
                            }),
                    )
                }
            }
        }
        if let Some(result) = self.write.and_then(|id| app.responses.get(&id)) {
            if result.is_ok() {
                return true;
            }
            self.error = result.as_ref().err().map(|error| error.message.clone());
            self.write = None;
        }
        let blocked = design::offline(app.online).or(design::pending(
            self.write.is_some() || self.mcp_check.is_some() || pending(app, &self.path()),
        ));
        egui::ScrollArea::vertical()
            .max_height((height - 66.0).max(0.0))
            .show(ui, |ui| {
                if self.read.is_some() {
                    crate::skeleton::show(ui, crate::skeleton::Kind::Form);
                }
                if let Some(error) = &self.error {
                    ui.colored_label(RED, error);
                }
                if !self.loaded {
                    return;
                }
                if self.initial.is_none() && self.intent.is_none() {
                    ui.label(crate::tr!("Gilt ab dem nächsten OpenCode-Turn."));
                }
                match self.kind {
                    OptionKind::Model => {
                        let before = self.model.clone();
                        design::settings_field(ui, crate::tr!("Modell"), |ui| {
                            if self.initial.is_some() {
                                crate::model_settings::choice(
                                    ui,
                                    "session-model",
                                    &app.models.ready_catalog(),
                                    &mut self.model,
                                    "Default",
                                    blocked,
                                );
                            } else if let Some(current) = self.model.clone() {
                                let catalog = app.models.ready_catalog();
                                let label = crate::model_settings::label(&catalog, &current);
                                crate::model_settings::choice(
                                    ui,
                                    "session-model",
                                    &catalog,
                                    &mut self.model,
                                    &label,
                                    blocked,
                                );
                                if self.model.is_none() {
                                    self.model = Some(current);
                                }
                            }
                        });
                        let catalog = app.models.ready_catalog();
                        let selected = self.model.as_ref().or_else(|| {
                            crate::model_settings::effective_implementer(app, self.project)
                        });
                        if before != self.model {
                            crate::model_settings::normalize_reasoning(
                                &catalog,
                                selected,
                                &mut self.reasoning,
                            );
                        }
                        design::settings_field(ui, crate::tr!("Reasoning"), |ui| {
                            crate::model_settings::reasoning_choice(
                                ui,
                                "session-reasoning",
                                &catalog,
                                selected,
                                &mut self.reasoning,
                                blocked,
                            );
                        });
                    }
                    OptionKind::Mcps if self.mcp_editable => {
                        ui.add_enabled_ui(blocked.is_none(), |ui| {
                            crate::mcp_settings::task_choices(ui, app, self.project, &mut self.mcps)
                        });
                    }
                    OptionKind::Mcps => {
                        ui.label(crate::tr!("Diese Session erlaubt keine MCP-Tools."));
                    }
                }
            });
        if !self.loaded || matches!(self.kind, OptionKind::Mcps) && !self.mcp_editable {
            return false;
        }
        let bottom = ui.cursor().top() + design::SETTINGS_FOOTER_HEIGHT;
        let save = design::settings_footer(ui, bottom, |ui| {
            design::button(ui, egui::Button::new(crate::tr!("Speichern")), blocked).clicked()
        });
        if !save && !checked {
            return false;
        }
        if !checked && self.initial.is_none() && matches!(self.kind, OptionKind::Mcps) {
            self.mcp_check = Some(crate::model_settings::ephemeral(
                app,
                "GET",
                format!("/v1/projects/{}/mcp/local", self.project),
                Value::Null,
            ));
            return false;
        }
        crate::mcp_settings::reconcile_selection(app, self.project, &mut self.mcps);
        if let Some(id) = self.initial {
            if let Some(tab) = app.tabs.iter_mut().find(|t| t.direct_id == Some(id)) {
                match self.kind {
                    OptionKind::Model => {
                        tab.direct_options.model = self.model.clone();
                        tab.direct_options.reasoning = self.reasoning.clone();
                    }
                    OptionKind::Mcps => tab.direct_options.mcps = self.mcps.clone(),
                }
            }
            return true;
        }
        if self.intent.is_some() {
            if let Some(body) = self.intent_body() {
                self.write = Some(app.write(self.kind.title(), "PUT", self.path(), body));
            }
            return false;
        }
        let change = match self.kind {
            OptionKind::Model => self
                .model
                .clone()
                .map(|model| SessionOptionChange::Selection {
                    model,
                    reasoning: self.reasoning.clone(),
                }),
            OptionKind::Mcps => self.mcps.clone().map(SessionOptionChange::OptionalMcps),
        };
        if let Some(change) = change {
            self.write = Some(app.write(
                self.kind.title(),
                "PUT",
                self.path(),
                json!(SetSessionOptions {
                    request_id: RequestId::new(),
                    change
                }),
            ));
        }
        false
    }
}

pub(crate) fn tab_controls(
    ui: &mut egui::Ui,
    app: &mut App,
    index: usize,
    direct: &Direct,
    prompt_blocked: bool,
    footer: &mut crate::dialogs::SessionPromptFooter,
) -> Option<u64> {
    app.snapshot.as_ref()?;
    if prompt_blocked || direct.state == DirectState::Archived {
        return None;
    }
    let selection = initial_choices(None, app, index, direct);
    let blocked = (direct.selection.is_none() && selection.is_none())
        .then_some(crate::tr!("Wähle einen verfügbaren Runner aus."));
    if direct.selection.is_none() {
        footer.details = app.session_execution_details(None, selection.as_ref(), direct.project_id);
    }
    let mut composer = app
        .session_prompts
        .remove(&direct.id)
        .unwrap_or_else(|| TaskDialog::session(app, direct.project_id, direct.id));
    let submitted = ui
        .push_id(direct.id, |ui| {
            composer.show_prompt_in_session(ui, app, Some((blocked, selection)), None, None, footer)
        })
        .inner;
    app.session_prompts.insert(direct.id, composer);
    submitted
}

pub(crate) fn intent_approval(
    ui: &mut egui::Ui,
    app: &mut App,
    question: &Question,
    intent: &DirectIntent,
) {
    let path = format!("/v1/questions/{}/answer", question.id);
    let supported = app
        .snapshot
        .as_ref()
        .is_some_and(|s| server_supports(s, CAPABILITY));
    let blocked = design::offline(app.online)
        .or(design::incompatible(!supported))
        .or(design::pending(pending(app, &path)));
    ui.group(|ui| {
        ui.label(egui::RichText::new(&intent.title).strong());
        crate::conversation::markdown(ui, app, &intent.prompt);
        ui.horizontal_wrapped(|ui| {
            let approve = if intent.enqueue {
                crate::tr!("Aufgabe einreihen")
            } else {
                crate::tr!("Entwurf speichern")
            };
            for (decision, label) in [("once", approve), ("reject", crate::tr!("Ablehnen"))] {
                let action = design::button(ui, egui::Button::new(label), blocked)
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                #[cfg(test)]
                if decision == "once" {
                    ui.data_mut(|d| {
                        d.insert_temp(egui::Id::new("test-chat-intent-confirm"), action.rect)
                    });
                }
                if action.clicked() {
                    app.write(
                        label,
                        "POST",
                        path.clone(),
                        json!(AnswerQuestion {
                            request_id: RequestId::new(),
                            legacy_revision: None,
                            answer: json!({"decision":decision}),
                        }),
                    );
                }
            }
        });
    });
}

pub(crate) fn saved_intent_link(ui: &mut egui::Ui, app: &mut App, ticket: TicketId, draft: bool) {
    let label = if draft {
        crate::tr!("Entwurf gespeichert. Öffnen")
    } else {
        crate::tr!("Intent gespeichert und eingereiht. Öffnen")
    };
    let action = ui.link(label);
    #[cfg(test)]
    ui.data_mut(|d| d.insert_temp(egui::Id::new("test-chat-intent-open"), action.rect));
    if action.clicked() {
        if draft
            && app
                .snapshot
                .as_ref()
                .is_some_and(|s| s.tickets.iter().any(|t| t.id == ticket))
        {
            app.edit_task(ticket);
        } else {
            app.view_intent_run(ticket, None);
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/directs/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/unit/directs/deferred_release.rs"]
mod deferred_release_tests;
