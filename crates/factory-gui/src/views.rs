use crate::{
    app::{badge, App, AMBER, BLUE, GREEN, MUTED, RED},
    conversation, design,
    dialogs::{json_read, Dialog},
    model::*,
};
use egui::{self, emath::GuiRounding, Color32, RichText};
use factory_core::*;
use factory_protocol::*;
use serde_json::json;
use std::collections::BTreeMap;
pub(crate) mod workspace;

const HEADER_PADDING: i8 = 10;
const HEADER_ROW_GAP: f32 = 2.0;
const HEADER_HEIGHT: f32 =
    HEADER_PADDING as f32 + design::ICON_BUTTON_SIZE + HEADER_ROW_GAP + design::SECTION_TAB_HEIGHT;
const SIDEBAR_WIDTH: f32 = 300.0;
const PAGE_HEADER_PADDING: i8 = 12;
const HEADER_LOGO_HEIGHT: f32 = (design::SECTION_TAB_HEIGHT + 2.0 * HEADER_PADDING as f32) * 4.0
    / 3.0
    - 2.0 * HEADER_PADDING as f32;

fn page_header_row<R>(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), design::ICON_BUTTON_SIZE),
        egui::Layout::left_to_right(egui::Align::Center),
        content,
    )
    .inner
}

struct SessionPromptState {
    show_composer: bool,
    send_blocked: Option<&'static str>,
    finishing_factory_turn: bool,
}

#[derive(Default)]
struct SessionListLayout {
    rows: Vec<CommandId>,
    list: egui_virtual_list::VirtualList,
}

pub(crate) enum IntentDeletion {
    Full,
    Inactive,
    Failed(CommandId),
}

pub(crate) fn intent_deletion(s: &Snapshot, t: &Ticket) -> Option<IntentDeletion> {
    if t.draft
        && t.status == TicketState::Draft
        && t.execution_command.is_none()
        && server_supports(s, DELETE_INACTIVE_TASK_CAPABILITY)
    {
        return Some(IntentDeletion::Inactive);
    }
    if server_supports(s, DELETE_TASK_CAPABILITY) {
        return Some(IntentDeletion::Full);
    }
    let command = task_command(s, t);
    if server_supports(s, DELETE_INACTIVE_TASK_CAPABILITY) {
        return (t.execution_command.is_none()
            || command.is_some_and(|c| {
                matches!(c.state, CommandState::Succeeded | CommandState::Failed)
            }))
        .then_some(IntentDeletion::Inactive);
    }
    t.execution_command
        .filter(|_| {
            server_supports(s, DELETE_FAILED_TASK_CAPABILITY)
                && matches!(
                    t.status.lifecycle(),
                    TicketState::InProgress | TicketState::RecoveryQueued
                )
                && command.is_some_and(|c| {
                    c.state == CommandState::Failed
                        && matches!(
                            c.kind,
                            CommandKind::PrepareWorkspace
                                | CommandKind::RunAgent
                                | CommandKind::TargetGit
                        )
                })
        })
        .map(IntentDeletion::Failed)
}

impl IntentDeletion {
    pub(crate) fn confirmation(self, t: &Ticket) -> Dialog {
        let request_id = RequestId::new();
        let (suffix, body) = match self {
            Self::Full => ("/intent", json!(DeleteTask { request_id })),
            Self::Inactive => (
                "/inactive",
                json!(DeleteInactiveTask {
                    request_id,
                    expected_revision: t.revision,
                    execution_command: t.execution_command,
                }),
            ),
            Self::Failed(failed_command) => (
                "",
                json!(DeleteFailedTask {
                    request_id,
                    expected_revision: t.revision,
                    failed_command,
                }),
            ),
        };
        let name = task_intent_text(t);
        let help = if t.status == TicketState::Draft {
            crate::tr!("Entwurf „{}“ endgültig löschen?", name)
        } else if suffix == "/intent" {
            crate::tr!("Intent „{}“ löschen? Die Factory fordert bei einem laufenden Intent einen Stopp an. Geteilte Arbeit, OpenCode-Verlauf und Dateien bleiben erhalten.", name)
        } else {
            crate::tr!(
                "Intent „{}“ löschen? Der OpenCode-Verlauf und Dateien bleiben erhalten.",
                name
            )
        };
        let mut dialog = Dialog::form(
            crate::tr!("Intent löschen"),
            &help,
            "DELETE",
            format!("/v1/tasks/{}{suffix}", t.id),
            body,
        );
        if let Dialog::Form(form) = &mut dialog {
            form.draft_delete = (t.status == TicketState::Draft).then_some(t.id);
        }
        dialog
    }
}

pub(crate) fn intent_action_label(action: IntentAction) -> &'static str {
    match action {
        IntentAction::Requeue => crate::tr!("Neu einreihen"),
        IntentAction::Implement => crate::tr!("Jetzt implementieren"),
        IntentAction::Validate => crate::tr!("Jetzt validieren"),
        IntentAction::Merge => crate::tr!("Jetzt mergen"),
        IntentAction::Accept => crate::tr!("Intent abnehmen"),
        IntentAction::Unarchive => crate::tr!("Aus Archiv holen"),
        IntentAction::Archive => crate::tr!("Intent archivieren"),
    }
}

fn intent_list_metadata(
    ui: &mut egui::Ui,
    attachments: usize,
    created_unix_ms: u64,
    milestones: design::IntentMilestones,
    offline: crate::runner_status::Offline,
    animate: bool,
) {
    let unit = if attachments == 1 {
        crate::tr!("Anhang")
    } else {
        crate::tr!("Anhänge")
    };
    let text = format!("{attachments} {unit} · {}", timestamp(created_unix_ms));
    design::intent_list_footer(ui, offline.metadata(text), milestones, animate);
}

fn session_menu_item(ui: &mut egui::Ui, label: &str, blocked: Option<&str>) -> egui::Response {
    let button =
        egui::Button::selectable(false, label).min_size(egui::vec2(ui.available_width(), 24.0));
    let response =
        design::button(ui, button, blocked).on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        ui.close();
    }
    response
}

pub(crate) fn intent_action_blocker(
    snapshot: &Snapshot,
    ticket: &Ticket,
    action: IntentAction,
) -> Option<&'static str> {
    if !server_supports(snapshot, INTENT_STATE_CAPABILITY) {
        return Some(crate::tr!(
            "Aktualisiere den Factory-Server für eindeutige Intent-Zustände."
        ));
    }
    if !action.permitted_by(ticket.status) {
        return Some(crate::tr!(
            "Diese Aktion ist im aktuellen Intent-Zustand nicht erlaubt."
        ));
    }
    if ticket.status == TicketState::Draft {
        return Some(crate::tr!("Gib den Entwurf zuerst frei."));
    }
    let lookup = |id| snapshot.commands.iter().find(|command| command.id == id);
    let execution = ticket.execution_command.and_then(lookup);
    if execution.is_some_and(|execution| {
        snapshot.deferred_manual_turns.iter().any(|c| {
            c.session_root() == execution.session_root() && c.state == CommandState::Pending
        })
    }) {
        return Some(crate::tr!(
            "Ein Chat-Prompt wartet bereits auf den laufenden Turn."
        ));
    }
    let streams = [execution, ticket.requested_session.and_then(lookup)]
        .map(|command| command.map(|c| c.stream_id));
    if snapshot.commands.iter().any(|c| {
        matches!(c.state, CommandState::Pending | CommandState::Accepted)
            && (streams.contains(&Some(c.stream_id))
                || Some(&c.id) == snapshot.intent_routing_commands.get(&ticket.id)
                || snapshot.streams.iter().any(|stream| {
                    stream.id == c.stream_id && stream.ticket_ids.contains(&ticket.id)
                })
                || c.agent_spec
                    .as_ref()
                    .is_some_and(|spec| spec.review_of == Some(ticket.id)))
    }) || (ticket.execution_command.is_some()
        && execution.is_none()
        && ticket.status.lifecycle() == TicketState::InProgress)
    {
        return Some(crate::tr!(
            "Für den Intent läuft noch ein Auftrag oder er ist bereits eingeplant."
        ));
    }
    if !matches!(action, IntentAction::Requeue | IntentAction::Accept)
        && snapshot
            .projects
            .iter()
            .any(|p| p.id == ticket.project_id && p.paused)
    {
        return Some(crate::tr!("Setze zuerst das pausierte Projekt fort."));
    }
    if matches!(action, IntentAction::Validate | IntentAction::Merge) {
        let result = |c: &RunnerCommand| {
            matches!(&c.result, Some(CommandOutput::Agent { agent })
            if publication_was_confirmed(&agent.summary))
        };
        let source = execution.and_then(|c| {
            let source = publication_session_source(snapshot, c)?;
            if source.id != c.id && result(c) {
                return None;
            }
            Some(source)
        });
        let Some((source, report)) = source.and_then(|c| match &c.result {
            Some(CommandOutput::Agent { agent })
                if c.state == CommandState::Succeeded
                    && !c.requires_target_git()
                    && c.agent_spec.as_ref().is_some_and(|spec| !spec.read_only)
                    && agent.phase == AgentPhase::Succeeded
                    && !agent.summary.trim().is_empty() =>
            {
                Some((c, agent.summary.as_str()))
            }
            _ => None,
        }) else {
            return Some(crate::tr!(
                "Kein abgeschlossener Arbeitsstand vorhanden. Starte zuerst die Implementierung."
            ));
        };
        if snapshot
            .commands
            .iter()
            .rev()
            .take_while(|c| c.id != source.id)
            .any(|c| {
                Some(c.id) != ticket.execution_command
                    && c.stream_id == source.stream_id
                    && c.kind == CommandKind::RunAgent
                    && (retired_worktree_after_publication(c)
                        || c.agent_spec
                            .as_ref()
                            .is_none_or(|spec| spec.role != MERGER_ROLE))
            })
        {
            return Some(crate::tr!("Ein neuerer Lauf hat den Arbeitsstand abgelöst. Starte die Implementierung erneut."));
        }
        if snapshot.questions.iter().any(|q| {
            q.command_id == source.id
                && matches!(
                    q.state,
                    QuestionState::Pending | QuestionState::AnswerQueued | QuestionState::Rejected
                )
        }) {
            return Some(crate::tr!(
                "Kläre zuerst die offenen Fragen oder reihe den Intent neu ein."
            ));
        }
        if action == IntentAction::Merge
            && (report.lines().next() != Some(PUBLICATION_PREPARED_PREFIX)
                || report.lines().nth(1) == Some(NO_GIT_CHANGES_MARKER)
                || !implementer_needs_review_snapshot(source))
        {
            return Some(crate::tr!(
                "Kein unveröffentlichter Git-Snapshot mit Änderungen vorhanden."
            ));
        }
    }
    None
}

fn initial_prompt_row<'a>(
    command: CommandId,
    id: String,
    created: u64,
    text: &str,
    names: impl Iterator<Item = &'a str>,
) -> (CommandId, std::sync::Arc<ArchivedMessage>) {
    let parts = names
        .map(|name| json!({"type":"file","name":name}))
        .collect::<Vec<_>>();
    (
        command,
        std::sync::Arc::new(ArchivedMessage {
            sequence: 0,
            sample_revision: 0,
            captured_unix_ms: created,
            message: json!({"id":id,"type":"user","text":text,"parts":parts}),
        }),
    )
}

#[derive(Default)]
pub(crate) struct SubagentView {
    owner: Option<(String, CommandId)>,
    list: Option<factory_protocol::subagents::SubagentPage>,
    selected: Option<String>,
    page: Option<factory_protocol::subagents::SubagentWindow>,
    pages: BTreeMap<String, factory_protocol::subagents::SubagentWindow>,
    shell: Option<factory_protocol::subagents::NativeShell>,
    shell_request: Option<(u64, String)>,
    shell_dirty: bool,
    shell_error: Option<String>,
    shell_retry_after: Option<std::time::Instant>,
    request: Option<(u64, bool, String)>,
    retry: Option<(bool, String)>,
    read_failed: bool,
    refresh_after: Option<std::time::Instant>,
    list_dirty: bool,
    page_dirty: bool,
}

#[cfg(test)]
#[path = "../tests/unit/views/subagent_retry_tests.rs"]
mod subagent_retry_tests;

pub(crate) fn subagents_changed(app: &mut App, event: Option<&factory_protocol::FactoryEvent>) {
    let view = &mut app.subagents;
    if event.is_none_or(|event| {
        matches!(event.kind.as_str(), "archive.subagents" | "archive.file")
            && view.owner.as_ref().is_some_and(|(_, command)| {
                command.to_string() == event.aggregate_id
                    || app.snapshot.as_deref().is_some_and(|s| {
                        s.commands.iter().any(|c| {
                            c.id.to_string() == event.aggregate_id && c.session_root() == *command
                        })
                    })
            })
    }) {
        if event.is_none_or(|event| event.kind == "archive.subagents") {
            view.list_dirty = true;
        }
        view.page_dirty = view.selected.is_some()
            && view
                .page
                .as_ref()
                .is_none_or(|page| !page.history.more_newer);
        view.shell_dirty = view.shell.is_some();
        view.refresh_after = None;
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/views/support/project_navigation_badges.rs"
));

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/views/support/agents_navigation_hides_zero_even_with_waiting_activity.rs"
));

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LogSource {
    Gui,
    Factory,
    Runner(RunnerId),
}

#[cfg(test)]
#[path = "../tests/unit/views/tests.rs"]
mod tests;

#[path = "views/command_actions.rs"]
mod command_actions;
#[path = "views/header.rs"]
mod header;
#[path = "views/intent_details.rs"]
mod intent_details;
#[path = "views/intent_lists.rs"]
mod intent_lists;
#[path = "views/log_export.rs"]
mod log_export;
#[path = "views/logs.rs"]
mod logs;
#[path = "views/projects.rs"]
mod projects;
mod run_status;
#[path = "views/session_actions.rs"]
mod session_actions;
#[path = "views/session_activity.rs"]
mod session_activity;
#[path = "views/session_content.rs"]
mod session_content;
#[path = "views/session_header.rs"]
mod session_header;
#[path = "views/session_lists.rs"]
mod session_lists;
mod session_rows;
#[path = "views/shell.rs"]
mod shell;
mod sidebar;
#[path = "views/status.rs"]
mod status;
#[path = "views/subagents.rs"]
mod subagents;
pub(crate) use log_export::log_event_message;
pub(crate) use log_export::log_event_source;
use log_export::log_export_dialog;
use log_export::log_source_name;
use status::analysis_gear_angle;
use status::indexed_navigation_badges;
pub(crate) use status::intent_display_color;
#[cfg(test)]
pub(crate) use status::intent_pill_color;
pub(crate) use status::intent_presentation;
use status::intent_status_badge;
pub(crate) use status::intent_wait_color;
pub(crate) use status::pill_status_color;
pub(crate) use status::project_activity_pill;
use status::project_navigation_badges_with_archive;
use status::session_list_pill;
use status::session_query_role;
pub(crate) use status::status_color;
