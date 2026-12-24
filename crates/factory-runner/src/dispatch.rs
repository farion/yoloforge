//! Inbox polling never awaits a command pass. Each pass owns its SQLite connection
//! and blocking thread; stream/session claims remain shared with maintenance.
use super::*;
use std::{collections::HashMap, sync::Arc};
#[path = "dispatch_policy.rs"]
mod policy;

type Output = HashMap<CommandId, factory_opencode::LiveOutput>;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum PassState { Waiting, Again, Retry }
type Pass = (Result<PassState>, Output);
type Receive=std::pin::Pin<Box<dyn std::future::Future<Output=
    std::result::Result<(Vec<RunnerCommand>,Option<u64>),ClientError>>+Send>>;

struct Lane {
    scope: Scope,
    task: lifecycle::Task<Pass>,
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
    wait_reports: HashMap<CommandId, lifecycle::Task<Result<()>>>,
    reported_wait: HashMap<CommandId, AgentProgress>,
    publication_retry_after: HashMap<CommandId, std::time::Instant>,
    rejected_state: HashMap<CommandId,(CommandState,u64,Option<AgentProgress>)>,
    output: Output,
    changed: Arc<tokio::sync::Notify>,
    observed: HashMap<CommandId,(RunnerCommand,Option<u64>)>,
    pending: Vec<RunnerCommand>,
    receive: Option<Receive>,
    factory_revision: Option<u64>,
    next: usize,
}

impl Lanes {
    #[cfg(test)]
    pub fn is_empty(&self) -> bool { self.active.is_empty() }
    pub fn wakeup(&self)->Arc<tokio::sync::Notify> {self.changed.clone()}

    pub fn receive(&mut self,client:&FactoryClient,runner:RunnerId,registration:RegistrationId,
        known:&[CommandId])->&mut Receive {
        self.receive.get_or_insert_with(|| {
            let client=client.clone();
            let known=known.to_vec();
            Box::pin(async move {client.pending_channel_update(runner,registration,20,&known).await})
        })
    }

    pub fn received(&mut self,commands:Vec<RunnerCommand>,revision:Option<u64>) {
        self.receive=None;
        if revision.is_none() || self.factory_revision!=revision {
            self.observed.clear();
            self.publication_retry_after.clear();
        }
        self.factory_revision=revision;
        self.pending=commands;
    }

    pub fn receive_failed(&mut self) {self.receive=None;}
    pub fn pending(&self)->Vec<RunnerCommand> {self.pending.clone()}
    pub fn retry_deadline(&self)->Option<std::time::Instant> {
        self.publication_retry_after.values().copied().min()
    }

    fn unchanged(&self,command:&RunnerCommand)->bool {
        command.kind==CommandKind::RunAgent && command.state==CommandState::Accepted
            && self.observed.get(&command.id).is_some_and(|(previous,revision)|
                previous==command && *revision==self.output.get(&command.id).map(|live|live.revision()))
    }
    fn awaits_reconciliation(&mut self,command:&RunnerCommand)->bool {
        let current=(command.state,command.ownership_epoch,command.agent_progress.clone());
        if self.rejected_state.get(&command.id)==Some(&current) {return true;}
        self.rejected_state.remove(&command.id);
        false
    }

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

    pub fn retain(&mut self, pending: &[RunnerCommand],health:&health::Health) {
        self.output.retain(|id, _| pending.iter().any(|c| c.id == *id));
        self.reported_wait.retain(|id,_|pending.iter().any(|c|c.id==*id));
        self.publication_retry_after.retain(|id,_|pending.iter().any(|c|c.id==*id));
        self.rejected_state.retain(|id,_| {
            let retained=pending.iter().any(|c|c.id==*id);
            if !retained {health.command(&format!("Command {id}"),&Ok::<_,anyhow::Error>(()));}
            retained
        });
        self.observed.retain(|id,_|pending.iter().any(|command|command.id==*id));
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
            for live in output.values() {live.wake_on_change(&self.changed);}
            self.output.extend(output);
            health.command(&format!("Command {id}"), &result);
            if publication::is_approved_publication(&lane.scope.command) && result.is_err() {
                // Backoff occupies no execution lane, worktree or model turn.
                self.publication_retry_after.insert(id,
                    std::time::Instant::now()+Duration::from_secs(15));
            } else if result.is_err() || matches!(result,Ok(PassState::Retry)) {
                self.publication_retry_after.insert(id,
                    std::time::Instant::now()+Duration::from_secs(3));
            } else {
                self.publication_retry_after.remove(&id);
            }
            if matches!(result,Ok(PassState::Again|PassState::Retry)) {
                self.observed.remove(&id);
            }
            if matches!(result,Ok(PassState::Again)) {self.changed.notify_one();}
            if let Err(error) = result {
                self.observed.remove(&id);
                if matches!(error.downcast_ref::<ClientError>(),Some(ClientError::Http {
                    code:Some(ErrorCode::WorkTransitionRejected|ErrorCode::WorkOwnershipChanged),..
                })) {
                    self.publication_retry_after.remove(&id);
                    let command=&lane.scope.command;
                    self.rejected_state.insert(id,(command.state,command.ownership_epoch,command.agent_progress.clone()));
                    eprintln!("Command {id}: waiting for changed assignment or command state; journal and results retained: {error:#}");
                    continue;
                }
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
        if self.awaits_reconciliation(command) {return Ok(());}
        if self.publication_retry_after.get(&command.id).is_some_and(|until|*until>std::time::Instant::now()) {
            return Ok(());
        }
        self.publication_retry_after.remove(&command.id);
        if self.unchanged(command) {return Ok(());}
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
                    let task=lifecycle::spawn(async move {
                        client.observe_agent_report(runner,registration,id,&report).await?;
                        Ok(())
                    });
                    task.notify_when_finished(&self.changed);
                    self.wait_reports.insert(id,task);
                }
            }
            return Ok(());
        }
        self.reported_wait.remove(&command.id);
        self.observed.insert(command.id,(command.clone(),self.output.get(&command.id).map(|live|live.revision())));
        let (client, args, health, readiness) = (client.clone(), args.clone(), health.clone(), readiness.clone());
        let journal = journal.maintenance_lane()?;
        let mut output = Output::new();
        if let Some(live) = self.output.remove(&command.id) { output.insert(command.id, live); }
        let command = command.clone();
        self.start(scope, move |cancelled| tokio::runtime::Handle::current().block_on(async move {
            let result = tokio::select! {
                biased;
                _ = cancelled => Ok(PassState::Waiting),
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
        task.notify_when_finished(&self.changed);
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
    fn unchanged_accepted_commands_sleep_until_a_factory_input_or_command_change() {
        let mut command=scope(ProjectId::new(),"worktrees/paused").command;
        command.state=CommandState::Accepted;
        let mut lanes=Lanes::default();
        lanes.received(vec![command.clone()],Some(7));
        lanes.observed.insert(command.id,(command.clone(),None));
        for _ in 0..100 {assert!(lanes.unchanged(&command));}
        // A transport timeout re-reading the same revision is not new work.
        lanes.received(vec![command.clone()],Some(7));
        assert!(lanes.unchanged(&command));
        // A resume/answer can change an input without changing RunnerCommand.
        lanes.received(vec![command.clone()],Some(8));
        assert!(!lanes.unchanged(&command));
        lanes.observed.insert(command.id,(command.clone(),None));
        let mut reassigned=command.clone();reassigned.ownership_epoch+=1;
        assert!(!lanes.unchanged(&reassigned));
        lanes.received(vec![command.clone()],None);
        assert!(!lanes.unchanged(&command),"Older servers keep their reconciliation semantics");
    }

    #[tokio::test]
    async fn command_receive_preserves_the_existing_wakeup_and_optional_revision_headers() {
        use axum::{routing::get,Json,Router};
        let router=Router::new().route("/v1/runners/{runner}/commands",get(||async {
            ([("x-factory-command-wakeup","1"),("x-factory-command-revision","42")],Json(Vec::<RunnerCommand>::new()))
        }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address=listener.local_addr().unwrap();
        let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
        let client=FactoryClient::new(&format!("http://{address}"),"test-command-wakeup-token-at-least-32").unwrap();
        let (commands,revision)=client.pending_channel_update(RunnerId::new(),RegistrationId::new(),0,&[]).await.unwrap();
        assert!(commands.is_empty());assert_eq!(revision,Some(42));
        server.abort();
    }

    #[tokio::test]
    async fn native_wakeups_do_not_cancel_and_recreate_the_factory_long_poll() {
        use axum::{routing::get,Json,Router};
        use std::sync::atomic::{AtomicUsize,Ordering};
        let calls=Arc::new(AtomicUsize::new(0));
        let entered=Arc::new(tokio::sync::Notify::new());
        let release=Arc::new(tokio::sync::Notify::new());
        let router=Router::new().route("/v1/runners/{runner}/commands",get({
            let (calls,entered,release)=(calls.clone(),entered.clone(),release.clone());
            move || {
                let (calls,entered,release)=(calls.clone(),entered.clone(),release.clone());
                async move {
                    calls.fetch_add(1,Ordering::SeqCst);
                    entered.notify_one();
                    release.notified().await;
                    ([("x-factory-command-wakeup","1"),("x-factory-command-revision","2")],Json(Vec::<RunnerCommand>::new()))
                }
            }
        }));
        let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address=listener.local_addr().unwrap();
        let server=tokio::spawn(async move {axum::serve(listener,router).await.unwrap()});
        let client=FactoryClient::new(&format!("http://{address}"),"test-command-wakeup-token-at-least-32").unwrap();
        let (runner,registration)=(RunnerId::new(),RegistrationId::new());
        let mut lanes=Lanes::default();
        tokio::select! {
            _=lanes.receive(&client,runner,registration,&[])=>panic!("Receive returned before release"),
            _=entered.notified()=>{},
        }
        for _ in 0..3 {
            let wakeup=lanes.wakeup();
            wakeup.notify_one();
            tokio::select! {
                _=lanes.receive(&client,runner,registration,&[])=>panic!("Native wakeup ended the HTTP request"),
                _=wakeup.notified()=>{},
            }
        }
        assert_eq!(calls.load(Ordering::SeqCst),1);
        release.notify_one();
        let (_,revision)=lanes.receive(&client,runner,registration,&[]).await.unwrap();
        assert_eq!(revision,Some(2));
        server.abort();
    }

    #[test]
    fn permanent_conflicts_wait_for_changed_state_without_reserving_other_work() {
        let mut command=scope(ProjectId::new(),"worktrees/rejected").command;
        let other=scope(ProjectId::new(),"worktrees/other");
        let mut lanes=Lanes::default();
        lanes.rejected_state.insert(command.id,(command.state,command.ownership_epoch,command.agent_progress.clone()));
        for _ in 0..100 {assert!(lanes.awaits_reconciliation(&command));}
        assert!(lanes.is_empty());
        assert!(lanes.blocker(&other).is_none());
        command.ownership_epoch+=1;
        assert!(!lanes.awaits_reconciliation(&command));
        assert!(lanes.rejected_state.is_empty());
    }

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
        lanes.retain(&[upload.command],&health::Health::default());
        assert_eq!(lanes.publication_retry_after.len(),1);
        lanes.retain(&[],&health::Health::default());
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
            (Ok(PassState::Waiting), Output::new())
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
            (Ok(PassState::Waiting), Output::new())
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
            (Ok(PassState::Waiting), Output::new())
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
        lanes.start(chat, |_| (Ok(PassState::Waiting), Output::new()));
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
