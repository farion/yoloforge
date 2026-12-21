use crate::models::ModelSelection;
use crate::{SaveTask, SubmitTask};
use factory_core::*;
use serde::{Deserialize, Serialize};

pub const ROLE: &str = "direct";
/// A Chat opens an existing directory, never a prepared Git worktree.
pub const CHECKOUT_WORKSPACE: &str = "chat-existing-checkout";

/// One main checkout per project in the selected Runner's own storage.
/// Use portable separators: the Factory may run on Linux for a Windows Runner.
pub fn runner_checkout(root: &str, project: ProjectId) -> String {
    format!("{}/.project-main/{project}", root.trim_end_matches(['/', '\\']))
}

#[test]
fn runner_main_checkout_paths_are_portable_and_project_scoped() {
    let project = ProjectId::new();
    for (root, expected) in [
        (r#"C:\Runner\workspaces\"#, format!(r#"C:\Runner\workspaces/.project-main/{project}"#)),
        ("/srv/runner/", format!("/srv/runner/.project-main/{project}")),
        (r#"\\host\share\runner\"#, format!(r#"\\host\share\runner/.project-main/{project}"#)),
    ] {
        assert_eq!(runner_checkout(root, project), expected);
        assert_ne!(runner_checkout(root, ProjectId::new()), expected);
    }
}

pub fn is_chat(command: &RunnerCommand) -> bool {
    command.agent_spec.as_ref().is_some_and(|spec| spec.role == ROLE)
}

pub fn uses_checkout(command: &RunnerCommand) -> bool {
    command.workspace_spec.as_ref().is_some_and(|spec| spec.branch == CHECKOUT_WORKSPACE)
}
pub const CAPABILITY: &str = "direct-sessions-v1";
pub const INTENT_APPROVAL: &str = "factory_direct_intent";
pub const FOLLOW_UP_CAPABILITY: &str = "direct-follow-up-intent-v1";
pub const PROPOSE_FINISH: &str = "factory_direct_propose_finish";
pub const SESSION_OPTIONS_CAPABILITY: &str = "session-options-v1";
pub const DELETE_CAPABILITY: &str = "direct-delete-v1";
pub const EMPTY_DELETE_CAPABILITY: &str = "direct-delete-empty-v1";
pub const ARCHIVE_CAPABILITY: &str = "direct-archive-v1";
/// POST /v1/directs/{id}/prompt accepts work even when a manual Direct is busy.
/// Its Direct response still describes the current turn, not the queued one.
pub const PROMPT_QUEUE_CAPABILITY: &str = "direct-prompt-queue-v1";

/// Presentation-only observations in the command stream. They never grant a start.
pub const STARTUP_PREFIX: &str = "direct-start:";
pub const SESSION_CREATED_WITHOUT_PROMPT: &str = "Session created; prompt not submitted yet";
pub const PROMPT_DELIVERY_WAIT: &str = "Wartet auf Zustellung";
pub const PROMPT_QUEUED_WAIT: &str = "In Warteschlange";
pub const PROMPT_HISTORY_WAIT: &str = "Wartet auf den Prompt im OpenCode-Verlauf";
pub fn startup_step(progress: Option<&AgentProgress>) -> Option<(&str, &str)> {
    let progress = progress.filter(|p| p.phase == AgentPhase::Starting)?;
    let step = progress.summary.strip_prefix(STARTUP_PREFIX)?;
    Some(step.split_once(':').unwrap_or((step, "")))
}

pub fn startup_progress(command: &RunnerCommand, step: &str, detail: &str) -> AgentProgress {
    AgentProgress {
        session_id: command.session_id(), message_id: agent_message_id(command.id),
        phase: AgentPhase::Starting,
        summary: format!("{STARTUP_PREFIX}{step}:{detail}"),
    }
}

pub fn reports_agent_startup(command: &RunnerCommand) -> bool {
    command.kind == CommandKind::RunAgent && command.agent_spec.as_ref().is_some_and(|spec|
        is_manual_role(&spec.role) || is_implementer(command) && !spec.discussion && !command.requires_target_git())
}

/// Late cosmetic updates cannot replace a delivered prompt, an error, or a terminal result.
pub fn accepts_startup_step(command: &RunnerCommand, step: &str) -> bool {
    if command.state == CommandState::Pending && step == "runner_wait" {
        return command.kind == CommandKind::PrepareWorkspace && startup_step(command.agent_progress.as_ref()).is_some()
            || reports_agent_startup(command);
    }
    if command.state != CommandState::Accepted { return false; }
    let current = command.agent_progress.as_ref();
    match command.kind {
        CommandKind::PrepareWorkspace => startup_step(current).is_some()
            && matches!(step, "clone" | "fetch" | "init_repository" | "worktree" | "harness"),
        CommandKind::RunAgent => reports_agent_startup(command)
            && current.is_none_or(|p| startup_step(Some(p)).is_some()
                || p.phase == AgentPhase::Starting && matches!(p.summary.as_str(),
                    AGENT_START_GRANT | SESSION_CREATED_WITHOUT_PROMPT))
            && matches!(step, "opencode" | "opencode_retry" | "session" | "mcp" | "mcp_wait" | "send"),
        _ => false,
    }
}

#[cfg(test)]
mod startup_tests {
    use super::*;

    #[test]
    fn late_startup_updates_do_not_replace_command_outcomes_or_regular_waits() {
        let mut command: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id": CommandId::new(), "stream_id": StreamId::new(), "runner_id": RunnerId::new(),
            "ownership_epoch": 1, "kind": "run_agent", "state": "accepted", "created_unix_ms": 1,
            "agent_spec": {"role": ROLE, "prompt": "", "profile": ExecutionProfile::default()}
        })).unwrap();
        command.state = CommandState::Pending;
        assert!(accepts_startup_step(&command, "runner_wait"));
        assert!(!accepts_startup_step(&command, "session"));
        command.state = CommandState::Accepted;
        assert!(!accepts_startup_step(&command, "runner_wait"));
        assert!(accepts_startup_step(&command, "opencode"));
        assert!(!accepts_startup_step(&command, "clone"));
        command.agent_spec.as_mut().unwrap().role = "implementer".into();
        assert!(accepts_startup_step(&command, "mcp_wait"));
        command.agent_spec.as_mut().unwrap().discussion = true;
        assert!(!accepts_startup_step(&command, "opencode"));
        command.agent_spec.as_mut().unwrap().discussion = false;
        let mut progress = startup_progress(&command, "session", "");
        progress.summary = AGENT_START_GRANT.into();
        command.agent_progress = Some(progress.clone());
        assert!(accepts_startup_step(&command, "session"));
        for summary in [PROMPT_DELIVERY_WAIT, PROMPT_QUEUED_WAIT, PROMPT_HISTORY_WAIT, "Wartet auf MCP: GitHub"] {
            progress.summary = summary.into();
            command.agent_progress = Some(progress.clone());
            assert!(!accepts_startup_step(&command, "send"));
        }
        progress.phase = AgentPhase::Running;
        command.agent_progress = Some(progress);
        assert!(!accepts_startup_step(&command, "opencode_retry"));
        command.agent_progress = None;
        command.state = CommandState::Failed;
        assert!(!accepts_startup_step(&command, "send"));
    }
}

/// A Direct prompt keeps the same execution identity while preparing, queued,
/// and running. The mutation request ID is unique across submissions.
pub fn prompt_command_id(request: RequestId) -> CommandId {
    CommandId(request.0)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SessionOptions {
    pub model: ModelSelection,
    pub optional_mcps: Vec<String>,
    pub mcp_editable: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetSessionOptions {
    pub request_id: RequestId,
    pub change: SessionOptionChange,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionOptionChange {
    Model(ModelSelection),
    OptionalMcps(Vec<String>),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteDirect {
    pub request_id: RequestId,
    /// Leave a chat that has since received work untouched.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub only_if_empty: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DirectWorktreeDiscard {
    pub request_id: RequestId,
    pub direct_id: CommandId,
    pub prepare_id: CommandId,
    pub last_command_id: CommandId,
    pub remove_worktree: bool,
}

pub fn is_manual_role(role: &str) -> bool {
    matches!(role, ROLE | crate::releases::AGENT_ROLE)
}

/// A failed conversational turn does not close its native session. All stream,
/// workspace, ownership and archive fences still apply at continuation start.
pub fn allows_failed_predecessor(spec: &AgentSpec, previous: &RunnerCommand, result: &Option<CommandOutput>) -> bool {
    matches!(result, Some(CommandOutput::Agent { agent }) if agent.phase == AgentPhase::Failed)
        && !previous.requires_target_git()
        && previous.agent_spec.as_ref().is_some_and(|prior| !prior.read_only && !spec.read_only
            && (is_manual_role(&spec.role) && prior.role == spec.role
                || (spec.manual_turn || spec.prompt == INTENT_RECOVERY_PROMPT) && prior.role.is_empty()))
}

#[test]
fn direct_and_engineer_continue_after_failure_without_crossing_roles() {
    for role in [ROLE, crate::releases::AGENT_ROLE] {
        let mut previous: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id":CommandId::new(), "stream_id":StreamId::new(), "runner_id":RunnerId::new(),
            "ownership_epoch":1, "kind":"run_agent", "state":"failed", "created_unix_ms":1,
            "agent_spec":{"role":role,"prompt":"failed script", "profile":ExecutionProfile::default()}
        })).unwrap();
        let failure = Some(CommandOutput::Agent { agent: AgentProgress {
            session_id:previous.session_id(), message_id:agent_message_id(previous.id),
            phase:AgentPhase::Failed, summary:"exit code: 1".into(),
        }});
        let mut spec=previous.agent_spec.clone().unwrap();
        spec.prompt="next prompt".into();
        assert!(allows_failed_predecessor(&spec,&previous,&failure));
        assert!(!allows_failed_predecessor(&spec,&previous,&None));
        let mut running=failure.clone();
        if let Some(CommandOutput::Agent { agent })=&mut running {agent.phase=AgentPhase::Running;}
        assert!(!allows_failed_predecessor(&spec,&previous,&running));
        spec.read_only=true;
        assert!(!allows_failed_predecessor(&spec,&previous,&failure));
        spec.read_only=false;
        previous.agent_spec.as_mut().unwrap().read_only=true;
        assert!(!allows_failed_predecessor(&spec,&previous,&failure));
        previous.agent_spec.as_mut().unwrap().read_only=false;
        for different in ["reviewer", MERGER_ROLE, ""] {
            previous.agent_spec.as_mut().unwrap().role=different.into();
            assert!(!allows_failed_predecessor(&spec,&previous,&failure));
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectIntent {
    pub title: String,
    pub prompt: String,
    pub enqueue: bool,
}

impl DirectIntent {
    pub fn native_request(question: &ExternalQuestion) -> ExternalQuestion {
        let mut native = question.clone();
        if Self::from_permission(question).is_some() {
            if let Some(payload) = native.payload.as_object_mut() {
                payload.remove("ticket_id");
                payload.remove("stage");
            }
        }
        native
    }

    /// Factory projects these existing payload fields from direct_intents and
    /// the current ticket row; they are not part of the native request.
    pub fn saved_result(question: &ExternalQuestion) -> Option<(TicketId, bool)> {
        if question.kind != QuestionKind::Permission { return None; }
        let draft = match question.payload["stage"].as_str()? {
            "draft" => true,
            "queued" => false,
            _ => return None,
        };
        Some((question.payload["ticket_id"].as_str()?.parse().ok()?, draft))
    }

    pub fn submission(&self, project_id: ProjectId, request_id: RequestId) -> SubmitTask {
        SubmitTask {
            task: SaveTask {
                request_id, project_id, id: None, expected_revision: Revision(0),
                requested_session: None, prompt: self.prompt.clone(), images: vec![],
            },
            draft: !self.enqueue, files: vec![], runner_selection: None,
            include_project_knowledge: None, grill_me: None, edit_token: None,
        }
    }

    pub fn from_permission(question: &ExternalQuestion) -> Option<Self> {
        if question.kind != QuestionKind::Permission || question.payload["action"] != INTENT_APPROVAL {
            return None;
        }
        serde_json::from_value(question.payload["metadata"]["direct_intent"].clone()).ok()
    }
}

#[test]
fn chat_creation_submits_a_saved_draft_or_enqueued_intent() {
    let project = ProjectId::new();
    for enqueue in [false, true] {
        let intent = DirectIntent { title: "Suche verbessern".into(),
            prompt: "Suche verbessern\n\nNach Datum sortieren.".into(), enqueue };
        let request = RequestId::new();
        let submission = intent.submission(project, request);
        assert_eq!(submission.draft, !enqueue);
        assert_eq!(submission.task.prompt, intent.prompt);
        assert_eq!(submission.task.project_id, project);
        assert_eq!(submission.task.request_id, request);
        assert_eq!(submission.task.expected_revision, Revision(0));
        assert!(submission.task.id.is_none());
        assert!(submission.task.requested_session.is_none(), "the Direct must remain independent");
    }
}

#[test]
fn chat_saved_links_require_a_factory_result_not_merely_approval() {
    let ticket = TicketId::new();
    let mut question = ExternalQuestion { kind: QuestionKind::Permission, external_id: "chat".into(),
        payload: serde_json::json!({"action":INTENT_APPROVAL,
            "metadata":{"direct_intent":{"title":"Title","prompt":"Brief","enqueue":false}}}) };
    assert!(DirectIntent::saved_result(&question).is_none());
    let original = question.clone();
    for (stage, draft) in [("draft", true), ("queued", false)] {
        question.payload["ticket_id"] = serde_json::json!(ticket);
        question.payload["stage"] = stage.into();
        assert_eq!(DirectIntent::saved_result(&question), Some((ticket, draft)));
        assert_eq!(DirectIntent::native_request(&question), original, "saved links cannot change native request identity");
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectState {
    Open,
    Archiving,
    Archived,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Direct {
    /// Read-time queue/publication projection; never persisted on the Direct.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_wait: Option<DirectQueueWait>,
    /// Read-time projection of the current turn; never stored on the Direct.
    #[serde(default)]
    pub decision_pending: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default)]
    pub release_agent: bool,
    pub id: CommandId,
    pub project_id: ProjectId,
    pub state: DirectState,
    pub created_unix_ms: u64,
    pub stream_id: Option<StreamId>,
    pub selection: Option<DirectSelection>,
    pub root_command_id: Option<CommandId>,
    pub current_command_id: Option<CommandId>,
    pub preparation_failed: bool,
}

impl Direct {
    pub fn is_unused(&self) -> bool {
        !self.release_agent && self.state == DirectState::Open
            && self.selection.is_none() && self.stream_id.is_none()
            && self.root_command_id.is_none() && self.current_command_id.is_none()
            && self.queue_wait.is_none() && !self.decision_pending && !self.preparation_failed
    }
}

#[test]
fn unused_chat_deletion_never_matches_work_or_engineers() {
    let empty: Direct = serde_json::from_value(serde_json::json!({
        "id":CommandId::new(), "project_id":ProjectId::new(), "state":"open",
        "created_unix_ms":1, "stream_id":null, "selection":null,
        "root_command_id":null, "current_command_id":null, "preparation_failed":false
    })).unwrap();
    assert!(empty.is_unused());
    for (field, value) in [
        ("release_agent", serde_json::json!(true)),
        ("state", serde_json::json!("archived")),
        ("state", serde_json::json!("archiving")),
        ("stream_id", serde_json::json!(StreamId::new())),
        ("root_command_id", serde_json::json!(CommandId::new())),
        ("current_command_id", serde_json::json!(CommandId::new())),
        ("selection", serde_json::json!({"runner_id":RunnerId::new(),"model":null,"optional_mcps":null})),
        ("queue_wait", serde_json::json!({"kind":"admission"})),
        ("decision_pending", serde_json::json!(true)),
        ("preparation_failed", serde_json::json!(true)),
    ] {
        let mut wire = serde_json::to_value(&empty).unwrap();
        wire[field] = value;
        assert!(!serde_json::from_value::<Direct>(wire).unwrap().is_unused(), "{field}");
    }
    let legacy = serde_json::json!({"request_id":RequestId::new()});
    let delete: DeleteDirect = serde_json::from_value(legacy.clone()).unwrap();
    assert!(!delete.only_if_empty);
    assert_eq!(serde_json::to_value(delete).unwrap(), legacy, "preserve receipt fingerprints");
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum DirectQueueWait {
    Publication,
    Paused,
    Admission,
    CurrentTurn,
    Retry(String),
}

#[test]
fn direct_queue_wait_is_optional_and_has_the_same_wire_shape_for_both_clients() {
    let legacy=serde_json::json!({
        "id":CommandId::new(),"project_id":ProjectId::new(),"state":"open","created_unix_ms":1,
        "stream_id":null,"selection":null,"root_command_id":null,"current_command_id":null,
        "preparation_failed":false
    });
    let mut direct:Direct=serde_json::from_value(legacy).unwrap();
    assert!(direct.queue_wait.is_none());
    assert!(serde_json::to_value(&direct).unwrap().get("queue_wait").is_none());
    for (wait,wire) in [
        (DirectQueueWait::Publication,serde_json::json!({"kind":"publication"})),
        (DirectQueueWait::Admission,serde_json::json!({"kind":"admission"})),
        (DirectQueueWait::CurrentTurn,serde_json::json!({"kind":"current_turn"})),
        (DirectQueueWait::Paused,serde_json::json!({"kind":"paused"})),
        (DirectQueueWait::Retry("fetch failed".into()),serde_json::json!({"kind":"retry","detail":"fetch failed"})),
    ] {
        direct.queue_wait=Some(wait.clone());
        let value=serde_json::to_value(&direct).unwrap();
        assert_eq!(value["queue_wait"],wire);
        assert_eq!(serde_json::from_value::<Direct>(value).unwrap().queue_wait,Some(wait));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuggestedAction { FollowUp, Release }

/// The same actionable Markdown contract as the conversation renderer.
pub fn suggestion(text: &str) -> Option<(SuggestedAction, &str)> {
    let text = text.trim_end();
    let (body, line) = text.rsplit_once('\n')?;
    let (label, destination) = line.strip_prefix('[')?.strip_suffix(')')?.split_once("](")?;
    let action = match (label.trim(), destination) {
        ("Folge-Intent erstellen", "yoloforge://direct/follow-up") => SuggestedAction::FollowUp,
        ("Release anlegen", "yoloforge://direct/release") => SuggestedAction::Release,
        _ => return None,
    };
    let (brief, blank) = body.rsplit_once('\n')?;
    if !blank.trim().is_empty() || brief.trim().is_empty() { return None; }
    use pulldown_cmark::{Event, Parser, Tag};
    Parser::new(text).into_offset_iter().any(|(event, range)| {
        range.start == body.len() + 1 && matches!(event,
            Event::Start(Tag::Link { dest_url, .. }) if dest_url.as_ref() == destination)
    }).then_some((action, brief.trim_end()))
}

/// Execution completion and user attention are independent. An idle signal or
/// another assistant message cannot dismiss a decision; a new user turn can.
pub fn pending_turn_decision(messages: &[serde_json::Value], completed_answer: &str) -> bool {
    let mut pending = false;
    for message in messages {
        if message["type"] == "user" && !message["id"].as_str().is_some_and(|id| id.starts_with("msg_factory_signal_")) {
            pending = false;
        } else if message["type"] == "assistant" {
            let Some(parts) = message["content"].as_array() else { continue; };
            let text = parts.iter().filter(|p| p["type"] == "text")
                .filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n");
            let needs_input = parts.iter().any(|p| p["type"] == "tool"
                && p["name"] == "factory_turn_signal" && p["state"]["status"] == "completed"
                && p["state"]["input"]["status"] == "needs_input");
            pending |= assistant_decision(message["finish"] == "stop", &text, needs_input);
        }
    }
    pending || suggestion(completed_answer).is_some()
}

/// Minimal facts shared by native rendering and relational navigation reads.
/// Completion/idle never clears a previous decision; only a genuine user turn does.
pub fn assistant_decision(stopped: bool, text: &str, needs_input: bool) -> bool {
    needs_input || stopped && suggestion(text).is_some()
}

#[cfg(test)]
mod decision_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn minimal_assistant_facts_match_native_decision_semantics() {
        for text in ["Fertig.","Bereit.\n\n[Release anlegen](yoloforge://direct/release)",
            "Weiter.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)",
            "```md\nWeiter.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)"] {
            for stopped in [false,true] {
                for needs_input in [false,true] {
                    let mut native=answer(text);
                    native["finish"]=json!(if stopped {"stop"} else {"tool-calls"});
                    native["content"].as_array_mut().unwrap().extend(signal(if needs_input {"needs_input"} else {"idle"})["content"]
                        .as_array().unwrap().iter().cloned());
                    assert_eq!(assistant_decision(stopped,text,needs_input),pending_turn_decision(&[native],""));
                }
            }
        }
    }

    fn answer(text: &str) -> serde_json::Value {
        json!({"type":"assistant","finish":"stop","content":[{"type":"text","text":text}]})
    }

    fn signal(status: &str) -> serde_json::Value {
        json!({"type":"assistant","content":[{"type":"tool","name":"factory_turn_signal",
            "state":{"status":"completed","input":{"status":status,"reason":"Turn finished"}}}]})
    }

    #[test]
    fn padded_action_labels_keep_exact_destinations_and_markdown_context() {
        let brief = "Blockierten Chat automatisch freigeben\n\nBeendete Läufe blockieren keine weiteren Prompts.";
        for padding in [" ", "  ", "\t"] {
            let offer = format!("{brief}\n\n[{padding}Folge-Intent erstellen{padding}](yoloforge://direct/follow-up)");
            assert_eq!(suggestion(&offer), Some((SuggestedAction::FollowUp, brief)));
            assert!(pending_turn_decision(&[answer(&offer)], ""));
            for invalid in [
                offer.replace("/follow-up", "/follow-up?project=other"),
                format!("```md\n{offer}"),
                format!("> {}", offer.replace('\n', "\n> ")),
                format!("{offer}\nWeiterer Text"),
            ] {
                assert!(suggestion(&invalid).is_none(), "{invalid}");
            }
        }
        assert_eq!(suggestion("Bereit.\n\n[ Release anlegen ](yoloforge://direct/release)"),
            Some((SuggestedAction::Release, "Bereit.")));
        assert!(suggestion("Bereit.\n\n[ Release anlegen ](yoloforge://direct/follow-up)").is_none());
    }

    #[test]
    fn offered_follow_up_wins_over_idle_and_completed_answers_until_user_decides() {
        let offer = "Statusermittlung korrigieren.\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)";
        let mut messages = vec![json!({"type":"user"}), signal("idle"), answer(offer)];
        assert!(pending_turn_decision(&messages, offer));
        messages.extend([signal("idle"), answer("Antwort abgeschlossen.")]);
        assert!(pending_turn_decision(&messages, "Antwort abgeschlossen."));
        messages.extend([json!({"type":"user","id":"msg_factory_signal_repair"}), signal("idle")]);
        assert!(pending_turn_decision(&messages, ""));
        messages.extend([json!({"type":"user","content":[{"type":"text","text":"Nein, danke."}]}),
            signal("idle"), answer("In Ordnung.")]);
        assert!(!pending_turn_decision(&messages, "In Ordnung."));
        assert!(pending_turn_decision(&[], offer), "Completion covers the archive sync interval");
    }

    #[test]
    fn explicit_decisions_survive_completion_but_plain_answers_need_no_input() {
        assert!(pending_turn_decision(&[signal("needs_input"), answer("Fertig.")], "Fertig."));
        assert!(!pending_turn_decision(&[signal("needs_input"), json!({"type":"user"}),
            signal("idle"), answer("Erledigt.")], "Erledigt."));
        for text in ["Fertig.", "Ein Folge-Intent ist nicht nötig.",
            "```md\nBeispiel\n\n[Folge-Intent erstellen](yoloforge://direct/follow-up)\n```",
            "> Beispiel\n>\n> [Folge-Intent erstellen](yoloforge://direct/follow-up)"] {
            assert!(!pending_turn_decision(&[signal("idle"), answer(text)], text), "{text}");
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DirectSelection {
    pub runner_id: RunnerId,
    pub model: Option<ModelSelection>,
    /// None uses the project's optional MCP defaults.
    pub optional_mcps: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateDirect {
    pub request_id: RequestId,
    pub project_id: ProjectId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PromptDirect {
    pub request_id: RequestId,
    pub prompt: String,
    pub selection: Option<DirectSelection>,
    #[serde(default)]
    pub images: Vec<PromptImage>,
    #[serde(default)]
    pub files: Vec<PromptFile>,
}

// Retained for replaying historical follow-up drafting receipts.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DirectFollowUpRun {
    pub command_id: CommandId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetDirectArchived {
    pub request_id: RequestId,
    /// Archive an idle Direct without changing its history or worktree.
    /// False only clears a legacy close preparation; archived Directs are read-only.
    pub archived: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectFinishAction { Adopt, Discard }

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DirectFinishPreview {
    pub ready: bool,
    pub source: Option<CommandId>,
    pub changes: Option<String>,
    pub can_adopt: bool,
    #[serde(default)]
    pub can_convert_with_changes: bool,
    #[serde(default)]
    pub proposal: Option<DirectFinishProposal>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DirectFinishProposal {
    pub action: String,
    pub title: String,
    pub summary: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FinishDirect {
    pub request_id: RequestId,
    pub action: DirectFinishAction,
    pub source: Option<CommandId>,
}
