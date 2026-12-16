//! Inbox polling never awaits a command pass. Each pass owns its SQLite connection
//! and blocking thread; stream/session claims remain shared with maintenance.
use super::*;
use std::{collections::HashMap, sync::Arc};

type Output = HashMap<CommandId, factory_opencode::LiveOutput>;
type Pass = (Result<bool>, Output);

struct Lane {
    scope: Scope,
    task: tokio::task::JoinHandle<Pass>,
    _stop: tokio::sync::oneshot::Sender<()>,
}

struct Scope {
    command: RunnerCommand,
    plan: Option<workspace::Plan>,
}

impl Scope {
    fn read_only_agent(&self) -> bool {
        self.command.kind == CommandKind::RunAgent && !self.command.requires_target_git()
            && self.command.agent_spec.as_ref().is_some_and(|s| s.read_only && matches!(s.role.as_str(),
                "orchestrator" | "orchestrator-question" | "orchestrator-memory" | "supervisor" | "memorizer"))
    }

    fn chat(&self) -> bool {
        !self.command.requires_target_git() && (self.command.agent_spec.as_ref()
            .is_some_and(|s| s.role == factory_protocol::directs::ROLE)
            || self.command.kind == CommandKind::PrepareWorkspace
                && factory_protocol::directs::startup_step(self.command.agent_progress.as_ref()).is_some())
    }

    fn blocker(&self, other: &Self) -> Option<&'static str> {
        if !independent_sessions(&self.command, &other.command) {
            return Some("Dieselbe Session wird gerade verarbeitet");
        }
        if workspace::key(&self.command) == workspace::key(&other.command) {
            return Some("Derselbe Worktree wird gerade verarbeitet");
        }
        if self.chat() || other.chat() || self.read_only_agent() || other.read_only_agent() {
            if let (Some(left), Some(right)) = (&self.plan, &other.plan) {
                if left.ready && right.ready && !paths_overlap(&left.path, &right.path)
                    && (!(self.command.requires_target_git() || other.command.requires_target_git())
                        || !paths_overlap(&left.common_dir, &right.common_dir)) {
                    return None;
                }
            }
            // Preparing a new, distinct chat worktree does not mutate an agent's
            // prepared worktree. Concurrent preparations/target Git stay ordered.
            for (prepare, agent) in [(self, other), (other, self)] {
                if prepare.chat() && prepare.command.kind == CommandKind::PrepareWorkspace
                    && agent.command.kind == CommandKind::RunAgent && !agent.command.requires_target_git()
                    && agent.plan.as_ref().is_some_and(|p| p.ready) {
                    return None;
                }
            }
        }
        Some("Git-/Worktree-Zugriff wartet auf einen laufenden Befehl")
    }
}

#[derive(Default)]
pub(super) struct Lanes {
    active: HashMap<CommandId, Lane>,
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

    fn blocker(&self, scope: &Scope) -> Option<(&'static str, CommandId)> {
        self.active.values().find_map(|lane|
            scope.blocker(&lane.scope).map(|reason| (reason, lane.scope.command.id)))
    }

    pub fn retain(&mut self, pending: &[RunnerCommand]) {
        self.output.retain(|id, _| pending.iter().any(|c| c.id == *id));
    }

    pub async fn collect(&mut self, health: &health::Health) -> Result<()> {
        let finished: Vec<_> = self.active.iter().filter(|(_, lane)| lane.task.is_finished())
            .map(|(id, _)| *id).collect();
        let mut lease_error = None;
        for id in finished {
            let lane = self.active.remove(&id).expect("finished lane");
            let (result, output) = lane.task.await?;
            self.output.extend(output);
            health.command(&format!("Command {id}"), &result);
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
        if self.active.contains_key(&command.id) { return Ok(()); }
        let scope = Scope { command: command.clone(),
            plan: journal.workspace_plan(&workspace::key(command))? };
        if let Some((reason, id)) = self.blocker(&scope) {
            let detail = format!("{reason}: {id}");
            if scope.chat() && command.state == CommandState::Pending {
                let progress = factory_protocol::directs::startup_progress(command, "runner_wait", &detail);
                if command.agent_progress.as_ref() != Some(&progress) {
                    startup::Updates::new(client, registration, command).show("runner_wait", &detail);
                }
            }
            return Ok(());
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn scope(project: ProjectId, path: &str) -> Scope {
        let command: RunnerCommand = serde_json::from_value(serde_json::json!({
            "id": CommandId::new(), "stream_id": StreamId::new(), "runner_id": RunnerId::new(),
            "ownership_epoch": 1, "kind": "run_agent", "state": "pending", "created_unix_ms": 1,
            "workspace_spec": {"project_id": project, "branch": path, "base_branch": "main"},
            "agent_spec": {"role": "direct", "prompt": "Hello", "profile": ExecutionProfile::default()}
        })).unwrap();
        let plan = workspace::Plan { spec: command.workspace_spec.clone().unwrap(),
            repository: "repo".into(), common_dir: "repo/.git".into(),
            path: path.into(), commit: "head".into(), ready: true };
        Scope { command, plan: Some(plan) }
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
        let chat = scope(project, "worktrees/chat");
        assert!(lanes.blocker(&chat).is_none());
        let mut preparation = scope(project, "worktrees/new");
        preparation.command.kind = CommandKind::PrepareWorkspace;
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
        for (_, lane) in lanes.active.drain() { lane.task.await.unwrap(); }
    }

    #[test]
    fn same_session_overlapping_paths_and_target_git_keep_their_locks() {
        let project = ProjectId::new();
        let chat = scope(project, "worktrees/chat");
        let mut other = scope(project, "worktrees/other");
        assert!(chat.blocker(&other).is_none()); // shared common Git directory is OK for isolated agents
        other.command.stream_id = chat.command.stream_id;
        assert!(chat.blocker(&other).unwrap().contains("Session"));
        other.command.stream_id = StreamId::new();
        other.plan.as_mut().unwrap().path = "worktrees/chat/nested".into();
        assert!(chat.blocker(&other).is_some());
        other.plan.as_mut().unwrap().path = "worktrees/other".into();
        other.command.kind = CommandKind::TargetGit;
        assert!(chat.blocker(&other).unwrap().contains("Git"));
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
