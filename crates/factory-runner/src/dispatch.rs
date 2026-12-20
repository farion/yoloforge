//! Inbox polling never awaits a command pass. Each pass owns its SQLite connection
//! and blocking thread; stream/session claims remain shared with maintenance.
use super::*;
use std::{collections::HashMap, path::Path, sync::Arc};
#[path = "dispatch_policy.rs"]
mod policy;

type Output = HashMap<CommandId, factory_opencode::LiveOutput>;
type Pass = (Result<bool>, Output);

fn chat_main_pending(command: &RunnerCommand, root: Option<&Path>) -> bool {
    command.state == CommandState::Pending && factory_protocol::directs::is_chat(command)
        && command.workspace_spec.as_ref().is_some_and(|spec|
            root.is_some_and(|root| spec.setup.as_ref().is_some_and(|setup|
                workspace::git_path(&project_sync::main_checkout(root, spec.project_id))
                    .is_ok_and(|path| Path::new(&setup.repository_path) == Path::new(path.as_ref()))
                    && !Path::new(&setup.repository_path).join(".git").is_dir())))
}

struct Lane {
    scope: Scope,
    task: tokio::task::JoinHandle<Pass>,
    _stop: tokio::sync::oneshot::Sender<()>,
}

struct Scope {
    command: RunnerCommand,
    plan: Option<workspace::Plan>,
    observation_only: bool,
}

impl Scope {
    fn isolated_agent(&self) -> bool {
        self.command.kind == CommandKind::RunAgent && !self.command.requires_target_git()
    }

    fn reports_startup(&self) -> bool {
        !self.command.requires_target_git() && (self.command.agent_spec.as_ref()
            .is_some_and(|s| s.role == factory_protocol::directs::ROLE)
            || self.command.kind == CommandKind::PrepareWorkspace
                && factory_protocol::directs::startup_step(self.command.agent_progress.as_ref()).is_some())
    }

    fn blocker(&self, other: &Self) -> Option<policy::Blocker> {
        // Only Factory execution owns Factory workspace reservations. A Chat
        // starts its own native session directly; it has no Factory access to
        // admit or reserve. Journal claims serialize passes of that same command.
        let (Some(left), Some(right)) = (self.factory_access(), other.factory_access()) else {
            return None;
        };
        // Recovery without an execution journal only observes/reports; it
        // never opens a worktree or sends a prompt. Its missing Git binding
        // must not reserve the whole runner while unrelated reviews wait.
        if independent_sessions(&self.command, &other.command)
            && self.command.stream_id != other.command.stream_id
            && (self.observation_only || other.observation_only) {
            return None;
        }
        policy::blocker(independent_sessions(&self.command, &other.command),
            self.command.stream_id == other.command.stream_id, left, right)
    }

    fn factory_access(&self) -> Option<policy::Access<'_>> {
        if factory_protocol::directs::is_chat(&self.command)
            || factory_protocol::directs::uses_checkout(&self.command) { return None; }
        Some(policy::Access {
            parallel: self.reports_startup() || self.isolated_agent(),
            preparation: self.command.kind == CommandKind::PrepareWorkspace,
            agent: self.isolated_agent(),
            target_git: self.command.requires_target_git(),
            plan: self.plan.as_ref().map(|plan| policy::Plan {
                ready: plan.ready, path: &plan.path, common_dir: &plan.common_dir,
            }),
        })
    }
}

#[derive(Default)]
pub(super) struct Lanes {
    active: HashMap<CommandId, Lane>,
    wait_reports: HashMap<CommandId, tokio::task::JoinHandle<Result<()>>>,
    reported_wait: HashMap<CommandId, AgentProgress>,
    publication_retry_after: HashMap<CommandId, std::time::Instant>,
    output: Output,
    next: usize,
}

impl Lanes {
    pub fn is_empty(&self) -> bool { self.active.is_empty() }

    pub fn order<'a>(&mut self, pending: &'a [RunnerCommand], known: &[CommandId]) -> Vec<&'a RunnerCommand> {
        if pending.is_empty() { return Vec::new(); }
        let start = self.next % pending.len();
        self.next = self.next.wrapping_add(1);
        let mut order: Vec<_> = (0..pending.len()).map(|offset| &pending[(start + offset) % pending.len()]).collect();
        // New chats get the first opportunity; retries still rotate so a slow
        // serial command cannot monopolize every newly available Git lane.
        order.sort_by_key(|c| !(c.state == CommandState::Pending && !known.contains(&c.id)));
        order
    }

    fn blocker(&self, scope: &Scope) -> Option<policy::Blocker> {
        self.active.values().find_map(|lane|
            scope.blocker(&lane.scope))
    }

    pub fn retain(&mut self, pending: &[RunnerCommand]) {
        self.output.retain(|id, _| pending.iter().any(|c| c.id == *id));
        self.reported_wait.retain(|id,_|pending.iter().any(|c|c.id==*id));
        self.publication_retry_after.retain(|id,_|pending.iter().any(|c|c.id==*id));
    }

    pub async fn collect(&mut self, health: &health::Health) -> Result<()> {
        let reported:Vec<_>=self.wait_reports.iter().filter(|(_,task)|task.is_finished())
            .map(|(id,_)|*id).collect();
        for id in reported {
            let result=self.wait_reports.remove(&id).expect("finished wait report").await?;
            if result.is_err() {self.reported_wait.remove(&id);}
            health.command(&format!("Command wait {id}"),&result);
            if result.as_ref().err().is_some_and(|error|
                error.downcast_ref().is_some_and(heartbeat::registration_lost)) {
                return result;
            }
        }
        let finished: Vec<_> = self.active.iter().filter(|(_, lane)| lane.task.is_finished())
            .map(|(id, _)| *id).collect();
        let mut lease_error = None;
        for id in finished {
            let lane = self.active.remove(&id).expect("finished lane");
            let (result, output) = lane.task.await?;
            self.output.extend(output);
            health.command(&format!("Command {id}"), &result);
            if publication::is_approved_publication(&lane.scope.command) && result.is_err() {
                // Backoff occupies no execution lane, worktree or model turn.
                self.publication_retry_after.insert(id,
                    std::time::Instant::now()+Duration::from_secs(15));
            } else {
                self.publication_retry_after.remove(&id);
            }
            if let Err(error) = result {
                if error.downcast_ref().is_some_and(heartbeat::registration_lost) {
                    lease_error = Some(error);
                } else {
                    eprintln!("Command {id} deferred; journal retained, retry follows: {error:#}");
                }
            }
        }
        if let Some(error) = lease_error { return Err(error); }
        Ok(())
    }

    pub fn admit(&mut self, client: &FactoryClient, journal: &Journal, args: &Args,
        registration: RegistrationId, health: &health::Health,
        readiness: &Arc<startup::Readiness>, command: &RunnerCommand,
    ) -> Result<()> {
        // A pending wait report must finish before actual work can publish
        // newer progress; otherwise a slow telemetry response could turn a
        // running command back into a wait. Other lanes remain independent.
        if self.active.contains_key(&command.id) || self.wait_reports.contains_key(&command.id) {
            return Ok(());
        }
        if self.publication_retry_after.get(&command.id).is_some_and(|until|*until>std::time::Instant::now()) {
            return Ok(());
        }
        // The independent project sync provisions the Runner's main checkout.
        // Keep the accepted prompt pending until that directory is available;
        // Chat execution itself never clones or creates a Factory worktree.
        if chat_main_pending(command, args.workspace_root.as_deref()) {
            let detail = "Wartet auf die Main-Arbeitskopie im Runner; Projektsynchronisierung läuft im Hintergrund";
            let progress = factory_protocol::directs::startup_progress(command, "runner_wait", detail);
            if command.agent_progress.as_ref() != Some(&progress) {
                startup::Updates::new(client, registration, command).show("runner_wait", detail);
            }
            return Ok(());
        }
        let scope = Scope { command: command.clone(),
            plan: if factory_protocol::directs::is_chat(command)
                || factory_protocol::directs::uses_checkout(command) { None }
                else { journal.workspace_plan(&workspace::key(command))? },
            observation_only: journal.record(command.id)?.is_some_and(|r| r.recovery_required) };
        if let Some(reason) = self.blocker(&scope) {
            let detail = reason.detail();
            if scope.reports_startup() && command.state == CommandState::Pending {
                let progress = factory_protocol::directs::startup_progress(command, "runner_wait", detail);
                if command.agent_progress.as_ref() != Some(&progress) {
                    startup::Updates::new(client, registration, command).show("runner_wait", detail);
                }
            }
            if command.kind==CommandKind::RunAgent && command.state==CommandState::Accepted {
                let report=wait_report(command,reason);
                if command.agent_progress.as_ref()!=Some(&report.progress)
                    && self.reported_wait.get(&command.id)!=Some(&report.progress) {
                    self.reported_wait.insert(command.id,report.progress.clone());
                    let (client,runner,id)=(client.clone(),args.id,command.id);
                    self.wait_reports.insert(id,tokio::spawn(async move {
                        client.observe_agent_report(runner,registration,id,&report).await?;
                        Ok(())
                    }));
                }
            }
            return Ok(());
        }
        self.reported_wait.remove(&command.id);
        let (client, args, health, readiness) = (client.clone(), args.clone(), health.clone(), readiness.clone());
        let journal = journal.maintenance_lane()?;
        let mut output = Output::new();
        if let Some(live) = self.output.remove(&command.id) { output.insert(command.id, live); }
        let command = command.clone();
        self.start(scope, move |cancelled| tokio::runtime::Handle::current().block_on(async move {
            let result = tokio::select! {
                biased;
                _ = cancelled => Ok(false),
                result = Box::pin(process_command(&client, &journal, &args, registration,
                    &health, &readiness, &mut output, command)) => result,
            };
            (result, output)
        }));
        Ok(())
    }

    fn start(&mut self, scope: Scope,
        job: impl FnOnce(tokio::sync::oneshot::Receiver<()>) -> Pass + Send + 'static,
    ) {
        let id = scope.command.id;
        let (stop, cancelled) = tokio::sync::oneshot::channel();
        let task = spawn_maintenance(move || job(cancelled));
        self.active.insert(id, Lane { scope, task, _stop: stop });
    }
}

fn wait_report(command:&RunnerCommand, reason:policy::Blocker)->factory_protocol::ObserveAgentReport {
    factory_protocol::ObserveAgentReport {
        ownership_epoch:command.ownership_epoch,
        recovery:Some(if reason==policy::Blocker::Session {
            factory_protocol::AgentRecoveryAction::WaitForTurn
        } else {factory_protocol::AgentRecoveryAction::WaitForWorktree}),
        progress:AgentProgress {session_id:command.session_id(),message_id:agent_message_id(command.id),
            phase:AgentPhase::Unknown,summary:format!("{}; der Runner setzt den Auftrag nach der Freigabe automatisch fort.",reason.detail())},
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_backoff_never_reserves_an_execution_lane_or_worktree() {
        let project=ProjectId::new();
        let upload=scope(project,"worktrees/upload");
        let next=scope(project,"worktrees/next");
        let mut lanes=Lanes::default();
        lanes.publication_retry_after.insert(upload.command.id,
            std::time::Instant::now()+Duration::from_secs(15));
        assert!(lanes.is_empty());
        assert!(lanes.blocker(&next).is_none());
        lanes.retain(&[upload.command]);
        assert_eq!(lanes.publication_retry_after.len(),1);
        lanes.retain(&[]);
        assert!(lanes.publication_retry_after.is_empty());
    }

    #[test]
    fn wait_reports_keep_native_identity_and_distinguish_turn_and_workspace_dependencies() {
        let scope=scope(ProjectId::new(),"worktrees/intent");
        for reason in [policy::Blocker::Session,policy::Blocker::Preparation,
            policy::Blocker::Worktree,policy::Blocker::Git] {
            let report=wait_report(&scope.command,reason);
            assert_eq!(report.ownership_epoch,scope.command.ownership_epoch);
            assert_eq!(report.progress.session_id,scope.command.session_id());
            assert_eq!(report.progress.message_id,agent_message_id(scope.command.id));
            assert_eq!(report.progress.phase,AgentPhase::Unknown);
            assert!(report.progress.summary.contains(reason.detail()));
            let action=report.recovery.unwrap();
            assert!(action.failure_state(false).is_none());
            assert_eq!(action.wait_state(false).unwrap().pill_status(),"technical");
            assert_eq!(action.wait_state(true).unwrap().overview(),TicketState::Validating.overview());
            assert_eq!(action==AgentRecoveryAction::WaitForTurn,reason==policy::Blocker::Session);
        }
    }

    fn scope(project: ProjectId, path: &str) -> Scope {
        let command: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id": CommandId::new(), "stream_id": StreamId::new(), "runner_id": RunnerId::new(),
            "ownership_epoch": 1, "kind": "run_agent", "state": "pending", "created_unix_ms": 1,
            "workspace_spec": {"project_id": project, "branch": path, "base_branch": "main"},
            "agent_spec": {"role": "implementer", "prompt": "Hello", "profile": ExecutionProfile::default()}
        })).unwrap();
        let plan = workspace::Plan { spec: command.workspace_spec.clone().unwrap(),
            repository: "repo".into(), common_dir: "repo/.git".into(),
            path: path.into(), commit: "head".into(), ready: true };
        Scope { command, plan: Some(plan), observation_only: false }
    }

    fn checkout_chat(project: ProjectId) -> Scope {
        let mut chat = scope(project, "unused-factory-plan");
        let spec = chat.command.workspace_spec.as_mut().unwrap();
        spec.branch = factory_protocol::directs::CHECKOUT_WORKSPACE.into();
        spec.setup = Some(ProjectSetup {
            runner_id: chat.command.runner_id, repository_source: String::new(),
            repository_path: "/personal/project".into(), service_registration: String::new(), harness: None,
        });
        chat.plan = None;
        chat.command.agent_spec.as_mut().unwrap().role = factory_protocol::directs::ROLE.into();
        chat
    }

    #[test]
    fn chat_prompt_waits_for_runner_main_without_creating_a_workspace_or_blocking_engineer() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let project = ProjectId::new();
        let mut chat = checkout_chat(project).command;
        let directory = project_sync::main_checkout(&root, project);
        chat.workspace_spec.as_mut().unwrap().setup.as_mut().unwrap().repository_path =
            factory_protocol::directs::runner_checkout(&workspace::git_path(&root).unwrap(), project);
        assert!(chat_main_pending(&chat, Some(&root)));
        assert!(!directory.exists(), "Admission only observes storage; background sync owns setup");
        let mut engineer = chat.clone();
        engineer.agent_spec.as_mut().unwrap().role = factory_protocol::releases::AGENT_ROLE.into();
        assert!(!chat_main_pending(&engineer, Some(&root)), "Engineer uses Factory main, not Runner storage");
        std::fs::create_dir_all(directory.join(".git")).unwrap();
        assert!(!chat_main_pending(&chat, Some(&root)), "The same prompt proceeds automatically after sync");
        std::fs::remove_dir(directory.join(".git")).unwrap();
        chat.state = CommandState::Accepted;
        assert!(!chat_main_pending(&chat, Some(&root)), "An existing native execution retains its recovery path");
        assert!(!chat_main_pending(&checkout_chat(project).command, Some(&root)),
            "Legacy native contexts must not wait on a different directory");
    }

    #[test]
    fn existing_checkout_chats_do_not_require_or_reserve_factory_worktrees() {
        let project = ProjectId::new();
        let mut chat = checkout_chat(project);
        let mut factory = scope(project, "worktrees/intent");
        factory.command.agent_spec.as_mut().unwrap().role = "implementer".into();
        let plan = factory.plan.clone();
        for kind in [CommandKind::RunAgent, CommandKind::PrepareWorkspace, CommandKind::TargetGit] {
            factory.command.kind = kind;
            for known_plan in [true, false] {
                factory.plan = if known_plan { plan.clone() } else { None };
                assert_eq!(chat.blocker(&factory), None, "Chat cannot need a Factory plan: {kind:?}");
                assert_eq!(factory.blocker(&chat), None, "Chat cannot reserve Factory Git access: {kind:?}");
            }
        }
        assert_eq!(chat.blocker(&checkout_chat(project)), None);
        chat.command.kind = CommandKind::PrepareWorkspace;
        chat.command.agent_spec = None;
        assert_eq!(chat.blocker(&factory), None, "Directory binding also needs no Git lane");
        assert_eq!(factory.blocker(&chat), None);

        factory.command.stream_id = chat.command.stream_id;
        assert_eq!(chat.blocker(&factory), None, "Chats have no Factory admission, even for the same stream");
        assert_eq!(factory.blocker(&chat), None);
        factory.command.stream_id = StreamId::new();
        chat.command.kind = CommandKind::RunAgent;
        factory.command.kind = CommandKind::RunAgent;
        factory.command.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
            root_command_id: chat.command.id, previous_command_id: chat.command.id,
        });
        assert_eq!(chat.blocker(&factory), None);
        assert_eq!(factory.blocker(&chat), None);
    }

    #[tokio::test]
    async fn slow_command_does_not_block_new_chat_in_same_project() {
        let project = ProjectId::new();
        let mut slow = scope(project, "worktrees/slow");
        slow.command.agent_spec.as_mut().unwrap().role = "implementer".into();
        let mut lanes = Lanes::default();
        let (entered, waiting) = tokio::sync::oneshot::channel();
        let (release, blocked) = std::sync::mpsc::channel();
        lanes.start(slow, move |_| {
            entered.send(()).unwrap();
            blocked.recv().unwrap();
            (Ok(true), Output::new())
        });
        waiting.await.unwrap();
        let chat = checkout_chat(project);
        assert!(lanes.blocker(&chat).is_none());
        let mut preparation = checkout_chat(project);
        preparation.command.kind = CommandKind::PrepareWorkspace;
        preparation.command.agent_spec = None;
        preparation.plan = None;
        assert!(lanes.blocker(&preparation).is_none());
        let (started, received) = tokio::sync::oneshot::channel();
        lanes.start(chat, move |_| {
            started.send(()).unwrap();
            (Ok(true), Output::new())
        });
        let started = tokio::time::timeout(Duration::from_secs(2), received).await;
        // Release even when the assertion fails: never strand a blocking worker.
        release.send(()).unwrap();
        started.unwrap().unwrap();
        for (_, lane) in lanes.active.drain() { lane.task.await.unwrap().0.unwrap(); }
    }

    #[test]
    fn missing_execution_observation_does_not_reserve_unrelated_worktrees() {
        let project = ProjectId::new();
        let mut recovery = scope(project, "lost");
        recovery.plan = None;
        recovery.observation_only = true;
        let mut review = scope(project, "review");
        review.command.agent_spec.as_mut().unwrap().role = "reviewer".into();
        assert!(recovery.blocker(&review).is_none());
        assert!(review.blocker(&recovery).is_none());
        review.command.stream_id = recovery.command.stream_id;
        assert!(review.blocker(&recovery).is_some());
        review.command.stream_id = StreamId::new();
        review.command.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
            root_command_id: recovery.command.id, previous_command_id: recovery.command.id,
        });
        assert!(review.blocker(&recovery).is_some());
        review.command.agent_spec.as_mut().unwrap().continuation = None;
        recovery.observation_only = false;
        assert!(review.blocker(&recovery).is_some(), "Actual Git access still needs its workspace binding");
    }

    #[test]
    fn same_session_overlapping_paths_and_target_git_keep_their_locks() {
        let project = ProjectId::new();
        let chat = scope(project, "worktrees/chat");
        let mut other = scope(project, "worktrees/other");
        assert!(chat.blocker(&other).is_none()); // shared common Git directory is OK for isolated agents
        other.command.stream_id = chat.command.stream_id;
        assert_eq!(chat.blocker(&other), Some(policy::Blocker::Worktree));
        other.command.stream_id = StreamId::new();
        other.command.agent_spec.as_mut().unwrap().continuation = Some(SessionContinuation {
            root_command_id: chat.command.id, previous_command_id: chat.command.id,
        });
        assert_eq!(chat.blocker(&other), Some(policy::Blocker::Session));
        other.command.agent_spec.as_mut().unwrap().continuation = None;
        other.plan.as_mut().unwrap().path = "worktrees/chat/nested".into();
        assert!(chat.blocker(&other).is_some());
        other.plan.as_mut().unwrap().path = "worktrees/other".into();
        other.command.kind = CommandKind::TargetGit;
        assert_eq!(chat.blocker(&other), Some(policy::Blocker::Git));
        other.plan.as_mut().unwrap().common_dir = "another/.git".into();
        assert!(chat.blocker(&other).is_none());
        other.plan = None;
        assert!(chat.blocker(&other).is_some());
    }

    #[test]
    fn preparations_and_unknown_bindings_stay_serialized() {
        let project = ProjectId::new();
        let mut first = scope(project, "first");
        let mut second = scope(project, "second");
        for scope in [&mut first, &mut second] {
            scope.command.kind = CommandKind::PrepareWorkspace;
            scope.plan = None;
        }
        assert!(first.blocker(&second).is_some());
        second.command.kind = CommandKind::RunAgent;
        assert!(first.blocker(&second).is_some());
    }

    #[tokio::test]
    async fn factory_workspace_wait_clears_after_preparation_and_next_poll_can_start_agent() {
        let project = ProjectId::new();
        let chat = scope(project, "worktrees/chat");
        let mut preparation = scope(project, "worktrees/chat");
        preparation.command.stream_id = chat.command.stream_id;
        preparation.command.kind = CommandKind::PrepareWorkspace;
        preparation.plan = None;
        let mut lanes = Lanes::default();
        let (release, blocked) = std::sync::mpsc::channel();
        lanes.start(preparation, move |_| {
            blocked.recv().unwrap();
            (Ok(true), Output::new())
        });
        assert_eq!(lanes.blocker(&chat), Some(policy::Blocker::Preparation));
        release.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while lanes.active.values().any(|lane| !lane.task.is_finished()) {
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        lanes.collect(&health::Health::default()).await.unwrap();
        assert!(lanes.blocker(&chat).is_none());
        lanes.start(chat, |_| (Ok(true), Output::new()));
        for (_, lane) in lanes.active.drain() { lane.task.await.unwrap().0.unwrap(); }
    }

    #[test]
    fn read_only_agents_keep_their_independent_lane() {
        let mut first = scope(ProjectId::new(), "first");
        let mut second = scope(ProjectId::new(), "second");
        for scope in [&mut first, &mut second] {
            let agent = scope.command.agent_spec.as_mut().unwrap();
            agent.role = "orchestrator".into();
            agent.read_only = true;
        }
        assert!(first.blocker(&second).is_none());
    }

    #[test]
    fn project_automation_and_its_preparation_never_queue_behind_isolated_intents() {
        let project = ProjectId::new();
        let mut intent = scope(project, "worktrees/intent");
        intent.command.agent_spec.as_mut().unwrap().role.clear();
        for role in ["orchestrator", "orchestrator-question", "supervisor", "memorizer",
            "release-agent", "merger"] {
            let mut automation = scope(project, "worktrees/automation");
            automation.command.agent_spec.as_mut().unwrap().role = role.into();
            assert!(automation.blocker(&intent).is_none(), "{role}");
            assert!(intent.blocker(&automation).is_none(), "{role}");
            automation.command.kind = CommandKind::PrepareWorkspace;
            automation.command.agent_spec = None;
            automation.plan = None;
            assert!(automation.blocker(&intent).is_none(), "prepare {role}");
            assert!(intent.blocker(&automation).is_none(), "prepare {role}");
            automation.plan = Some(intent.plan.as_ref().unwrap().clone());
            assert!(automation.blocker(&intent).is_some(), "overlapping prepare {role}");
            automation.plan = None;
            automation.command.stream_id = intent.command.stream_id;
            assert!(automation.blocker(&intent).is_some(), "same stream {role}");
        }
    }

    #[test]
    fn new_commands_get_priority_and_serial_retries_rotate() {
        let project = ProjectId::new();
        let first = scope(project, "first").command;
        let second = scope(project, "second").command;
        let pending = [first, second];
        let mut lanes = Lanes::default();
        assert_eq!(lanes.order(&pending, &[pending[0].id])[0].id, pending[1].id);
        let known: Vec<_> = pending.iter().map(|c| c.id).collect();
        let first_turn = lanes.order(&pending, &known)[0].id;
        let second_turn = lanes.order(&pending, &known)[0].id;
        assert_ne!(first_turn, second_turn);
    }
}
