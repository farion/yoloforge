//! Inbox polling never awaits a command pass. Each pass owns its SQLite connection
//! and blocking thread; stream/session claims remain shared with maintenance.
use super::*;
use std::{collections::HashMap, sync::Arc};
#[path = "dispatch_policy.rs"]
mod policy;

type Output = HashMap<CommandId, factory_opencode::LiveOutput>;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PassState {
    Waiting,
    Again,
    Retry,
    RecheckAt(std::time::Instant),
}

impl PassState {
    // A silent native session cannot wake the runner when its grace period ends.
    // Re-enter the normal observation path; the deadline never authorizes a POST.
    pub(super) fn after_observation(
        phase: AgentPhase,
        execution: Option<&agent::Execution>,
    ) -> Self {
        use factory_protocol::AgentRecoveryAction as Action;
        let recovery = execution.and_then(|a| a.recovery);
        if matches!(
            phase,
            AgentPhase::WaitingInput
                | AgentPhase::Succeeded
                | AgentPhase::Failed
                | AgentPhase::Interrupted
        ) {
            return Self::Waiting;
        }
        let now = std::time::Instant::now();
        let idle = Self::idle_recheck(
            phase,
            recovery,
            execution.and_then(|a| a.idle_without_result_since_ms),
            startup::unix_ms(),
            now,
        );
        if idle != Self::Waiting {
            return idle;
        }
        if phase == AgentPhase::Starting
            || phase == AgentPhase::Unknown && execution.is_none()
            || matches!(
                recovery,
                Some(
                    Action::DeliverPrompt
                        | Action::DeliverFollowup
                        | Action::WaitForPromptReceipt
                        | Action::ReconnectOpenCode
                        | Action::RestoreSession
                )
            )
        {
            return Self::RecheckAt(now + Duration::from_secs(3));
        }
        Self::Waiting
    }

    pub(super) fn idle_recheck(
        phase: AgentPhase,
        recovery: Option<AgentRecoveryAction>,
        since: Option<u64>,
        now_ms: u64,
        now: std::time::Instant,
    ) -> Self {
        if phase == AgentPhase::Starting
            && matches!(recovery, Some(AgentRecoveryAction::DeliverPrompt))
        {
            return Self::RecheckAt(now + Duration::from_secs(3));
        }
        if !matches!(
            phase,
            AgentPhase::Starting | AgentPhase::Unknown | AgentPhase::Finalizing
        ) {
            return Self::Waiting;
        }
        let Some(since) = since else {
            return Self::Waiting;
        };
        let due = since
            .min(now_ms)
            .saturating_add(agent::INACTIVE_RESULT_GRACE_MS);
        if due <= now_ms {
            if phase == AgentPhase::Finalizing {
                return Self::Retry;
            }
            return Self::RecheckAt(now + Duration::from_secs(3));
        }
        Self::RecheckAt(now + Duration::from_millis(due - now_ms))
    }
}
type Pass = (Result<PassState>, Output);

fn confirmed_assignment(inbox: &RunnerCommand, local: &RunnerCommand, reported: bool) -> bool {
    reported
        && inbox.id == local.id
        && inbox.runner_id == local.runner_id
        && inbox.stream_id == local.stream_id
        && inbox.ownership_epoch == local.ownership_epoch
        && inbox.kind == local.kind
        && inbox.created_unix_ms == local.created_unix_ms
}

pub(super) async fn deliver_output(
    client: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
    command: RunnerCommand,
    live: &factory_opencode::LiveOutput,
) -> Result<PassState> {
    let Some(_claim) = journal.claim_command(&command) else {
        return Ok(PassState::Retry);
    };
    let mut record = journal.receive(command)?;
    if record.recovery_required
        || record.result.is_some()
        || record.reported
        || record.inputs_purged
        || record.command.state != CommandState::Accepted
        || record
            .agent
            .as_ref()
            .is_none_or(|agent| !agent.prompt_attempted)
    {
        return Ok(PassState::Again);
    }
    let effective = setup::effective(args, &record.command)?;
    if archive::streams_live_output(&record.command) {
        containment::ready(&record, &effective).await?;
        archive::step_with_live_output(
            client,
            journal,
            &mut record,
            &effective,
            registration,
            Some(live),
        )
        .await?;
    } else {
        agent::capture(&mut record, &effective).await?;
        journal.save(&record)?;
        sync_excerpt(client, journal, registration, &record).await?;
    }
    Ok(PassState::Waiting)
}

type Receive = std::pin::Pin<
    Box<
        dyn std::future::Future<
                Output = std::result::Result<
                    (Vec<RunnerCommand>, Option<u64>, Option<Vec<CommandId>>),
                    ClientError,
                >,
            > + Send,
    >,
>;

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
        !self.command.requires_target_git()
            && (self
                .command
                .agent_spec
                .as_ref()
                .is_some_and(|s| s.role == factory_protocol::directs::ROLE)
                || self.command.kind == CommandKind::PrepareWorkspace
                    && factory_protocol::directs::startup_step(
                        self.command.agent_progress.as_ref(),
                    )
                    .is_some())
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
            && (self.observation_only || other.observation_only)
        {
            return None;
        }
        policy::blocker(
            independent_sessions(&self.command, &other.command),
            self.command.stream_id == other.command.stream_id,
            left,
            right,
        )
    }

    fn factory_access(&self) -> Option<policy::Access<'_>> {
        if factory_protocol::directs::is_chat(&self.command)
            || factory_protocol::directs::uses_checkout(&self.command)
        {
            return None;
        }
        Some(policy::Access {
            parallel: self.reports_startup() || self.isolated_agent(),
            preparation: self.command.kind == CommandKind::PrepareWorkspace,
            agent: self.isolated_agent(),
            target_git: self.command.requires_target_git(),
            plan: self.plan.as_ref().map(|plan| policy::Plan {
                ready: plan.ready,
                path: &plan.path,
                common_dir: &plan.common_dir,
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
    rejected_state: HashMap<CommandId, (CommandState, u64, Option<AgentProgress>)>,
    output: Output,
    last_output: HashMap<CommandId, std::time::Instant>,
    output_due: HashMap<CommandId, std::time::Instant>,
    recheck_due: HashMap<CommandId, std::time::Instant>,
    changed: Arc<tokio::sync::Notify>,
    observed: HashMap<CommandId, (RunnerCommand, Option<(u64, u64)>)>,
    pending: Vec<RunnerCommand>,
    receive: Option<Receive>,
    factory_revision: Option<u64>,
    next: usize,
}

impl Lanes {
    pub fn wakeup(&self) -> Arc<tokio::sync::Notify> {
        self.changed.clone()
    }

    pub fn receive(
        &mut self,
        client: &FactoryClient,
        runner: RunnerId,
        registration: RegistrationId,
        known: &[CommandId],
    ) -> &mut Receive {
        let revision = self.factory_revision;
        self.receive.get_or_insert_with(|| {
            let client = client.clone();
            let known = known.to_vec();
            Box::pin(async move {
                client
                    .pending_scoped(runner, registration, 20, &known, revision)
                    .await
            })
        })
    }

    pub fn received(
        &mut self,
        commands: Vec<RunnerCommand>,
        revision: Option<u64>,
        changed: Option<Vec<CommandId>>,
    ) {
        self.receive = None;
        if revision.is_none() || self.factory_revision != revision {
            if let Some(changed) =
                changed.filter(|_| self.factory_revision.is_some() && revision.is_some())
            {
                for id in changed {
                    self.observed.remove(&id);
                }
            } else {
                self.observed.clear();
            }
        }
        self.factory_revision = revision;
        self.pending = commands;
    }

    pub fn receive_failed(&mut self) {
        self.receive = None;
    }
    pub fn pending(&self) -> Vec<RunnerCommand> {
        self.pending.clone()
    }
    pub fn retry_deadline(&self) -> Option<std::time::Instant> {
        self.publication_retry_after
            .values()
            .chain(self.output_due.values())
            .chain(self.recheck_due.values())
            .copied()
            .min()
    }

    pub(super) fn expire_rechecks(&mut self, now: std::time::Instant) {
        self.recheck_due.retain(|id, due| {
            if *due > now {
                return true;
            }
            self.observed.remove(id);
            self.output_due.remove(id);
            false
        });
    }

    // Send the first visible change immediately. While streaming, use the
    // newest cumulative native projection once per window. No idle timer,
    // and no waiting in the lane when a control or terminal event arrives.
    fn defer_output(&mut self, id: CommandId, output_only: bool, now: std::time::Instant) -> bool {
        self.output_due.remove(&id);
        if !output_only {
            self.last_output.remove(&id);
            return false;
        }
        if let Some(due) = self
            .last_output
            .get(&id)
            .map(|last| *last + Duration::from_secs(1))
            .filter(|due| *due > now)
        {
            self.output_due.insert(id, due);
            return true;
        }
        false
    }

    fn unchanged(&self, command: &RunnerCommand) -> bool {
        command.kind == CommandKind::RunAgent
            && command.state == CommandState::Accepted
            && self
                .observed
                .get(&command.id)
                .is_some_and(|(previous, revision)| {
                    previous == command
                        && *revision == self.output.get(&command.id).map(|live| live.revisions())
                })
    }

    fn output_only(&self, command: &RunnerCommand, current: Option<(u64, u64)>) -> bool {
        command.kind == CommandKind::RunAgent
            && command.state == CommandState::Accepted
            && self
                .observed
                .get(&command.id)
                .is_some_and(|(previous, seen)| {
                    previous == command
                        && matches!((*seen,current),
                    (Some((a,b)),Some((c,d))) if a!=c && b==d)
                })
    }
    fn awaits_reconciliation(&mut self, command: &RunnerCommand) -> bool {
        let current = (
            command.state,
            command.ownership_epoch,
            command.agent_progress.clone(),
        );
        if self.rejected_state.get(&command.id) == Some(&current) {
            return true;
        }
        self.rejected_state.remove(&command.id);
        false
    }

    pub fn order<'a>(
        &mut self,
        pending: &'a [RunnerCommand],
        known: &[CommandId],
    ) -> Vec<&'a RunnerCommand> {
        if pending.is_empty() {
            return Vec::new();
        }
        let start = self.next % pending.len();
        self.next = self.next.wrapping_add(1);
        let mut order: Vec<_> = (0..pending.len())
            .map(|offset| &pending[(start + offset) % pending.len()])
            .collect();
        // New chats get the first opportunity; retries still rotate so a slow
        // serial command cannot monopolize every newly available Git lane.
        order.sort_by_key(|c| !(c.state == CommandState::Pending && !known.contains(&c.id)));
        order
    }

    fn blocker(&self, scope: &Scope) -> Option<policy::Blocker> {
        self.active
            .values()
            .find_map(|lane| scope.blocker(&lane.scope))
    }

    pub fn retain(&mut self, pending: &[RunnerCommand], health: &health::Health) {
        self.output
            .retain(|id, _| pending.iter().any(|c| c.id == *id));
        self.last_output
            .retain(|id, _| pending.iter().any(|c| c.id == *id));
        self.output_due
            .retain(|id, _| pending.iter().any(|c| c.id == *id));
        self.recheck_due
            .retain(|id, _| pending.iter().any(|c| c.id == *id));
        self.reported_wait
            .retain(|id, _| pending.iter().any(|c| c.id == *id));
        self.publication_retry_after
            .retain(|id, _| pending.iter().any(|c| c.id == *id));
        self.rejected_state.retain(|id, _| {
            let retained = pending.iter().any(|c| c.id == *id);
            if !retained {
                health.command(&format!("Command {id}"), &Ok::<_, anyhow::Error>(()));
            }
            retained
        });
        self.observed
            .retain(|id, _| pending.iter().any(|command| command.id == *id));
    }

    pub async fn collect(&mut self, health: &health::Health) -> Result<()> {
        let reported: Vec<_> = self
            .wait_reports
            .iter()
            .filter(|(_, task)| task.is_finished())
            .map(|(id, _)| *id)
            .collect();
        for id in reported {
            let result = self
                .wait_reports
                .remove(&id)
                .expect("finished wait report")
                .await?;
            if result.is_err() {
                self.reported_wait.remove(&id);
            }
            health.command(&format!("Command wait {id}"), &result);
            if result.as_ref().err().is_some_and(|error| {
                error
                    .downcast_ref()
                    .is_some_and(heartbeat::registration_lost)
            }) {
                return result;
            }
        }
        let finished: Vec<_> = self
            .active
            .iter()
            .filter(|(_, lane)| lane.task.is_finished())
            .map(|(id, _)| *id)
            .collect();
        let mut lease_error = None;
        for id in finished {
            let lane = self.active.remove(&id).expect("finished lane");
            let (result, output) = lane.task.await?;
            for live in output.values() {
                live.wake_on_change(&self.changed);
            }
            self.output.extend(output);
            health.command(&format!("Command {id}"), &result);
            if let Ok(PassState::RecheckAt(due)) = &result {
                self.recheck_due.insert(id, *due);
            }
            if publication::is_approved_publication(&lane.scope.command) && result.is_err() {
                // Backoff occupies no execution lane, worktree or model turn.
                self.publication_retry_after
                    .insert(id, std::time::Instant::now() + Duration::from_secs(15));
            } else if result.is_err() || matches!(result, Ok(PassState::Retry)) {
                self.publication_retry_after
                    .insert(id, std::time::Instant::now() + Duration::from_secs(3));
            } else {
                self.publication_retry_after.remove(&id);
            }
            if matches!(result, Ok(PassState::Again | PassState::Retry)) {
                self.observed.remove(&id);
            }
            if matches!(result, Ok(PassState::Again)) {
                self.changed.notify_one();
            }
            if let Err(error) = result {
                self.observed.remove(&id);
                if matches!(
                    error.downcast_ref::<ClientError>(),
                    Some(ClientError::Http {
                        code: Some(
                            ErrorCode::WorkTransitionRejected | ErrorCode::WorkOwnershipChanged
                        ),
                        ..
                    })
                ) {
                    self.publication_retry_after.remove(&id);
                    let command = &lane.scope.command;
                    self.rejected_state.insert(
                        id,
                        (
                            command.state,
                            command.ownership_epoch,
                            command.agent_progress.clone(),
                        ),
                    );
                    eprintln!("Command {id}: waiting for changed assignment or command state; journal and results retained: {error:#}");
                    continue;
                }
                if error
                    .downcast_ref()
                    .is_some_and(heartbeat::registration_lost)
                {
                    lease_error = Some(error);
                } else {
                    eprintln!("Command {id} deferred; journal retained, retry follows: {error:#}");
                }
            }
        }
        if let Some(error) = lease_error {
            return Err(error);
        }
        Ok(())
    }

    pub fn admit(
        &mut self,
        client: &FactoryClient,
        journal: &Journal,
        args: &Args,
        registration: RegistrationId,
        health: &health::Health,
        readiness: &Arc<startup::Readiness>,
        command: &RunnerCommand,
    ) -> Result<()> {
        // A pending wait report must finish before actual work can publish
        // newer progress; otherwise a slow telemetry response could turn a
        // running command back into a wait. Other lanes remain independent.
        if self.active.contains_key(&command.id) || self.wait_reports.contains_key(&command.id) {
            return Ok(());
        }
        if self.awaits_reconciliation(command) {
            return Ok(());
        }
        if self
            .publication_retry_after
            .get(&command.id)
            .is_some_and(|until| *until > std::time::Instant::now())
        {
            return Ok(());
        }
        self.publication_retry_after.remove(&command.id);
        if self.unchanged(command) {
            return Ok(());
        }
        let revisions = self.output.get(&command.id).map(|live| live.revisions());
        let output_only = self.output_only(command, revisions);
        if self.defer_output(command.id, output_only, std::time::Instant::now()) {
            return Ok(());
        }
        // The inbox may still contain the assignment while the long poll is
        // in flight. Never start another lane for a locally confirmed result.
        let record = journal.record(command.id)?;
        if record
            .as_ref()
            .is_some_and(|r| confirmed_assignment(command, &r.command, r.reported))
        {
            return Ok(());
        }
        let scope = Scope {
            command: command.clone(),
            plan: if factory_protocol::directs::is_chat(command)
                || factory_protocol::directs::uses_checkout(command)
            {
                None
            } else {
                journal.workspace_plan(&workspace::key(command))?
            },
            observation_only: record.is_some_and(|r| r.recovery_required),
        };
        if let Some(reason) = self.blocker(&scope) {
            let detail = reason.detail();
            if scope.reports_startup() && command.state == CommandState::Pending {
                let progress =
                    factory_protocol::directs::startup_progress(command, "runner_wait", detail);
                if command.agent_progress.as_ref() != Some(&progress) {
                    startup::Updates::new(client, registration, command)
                        .show("runner_wait", detail);
                }
            }
            if command.kind == CommandKind::RunAgent && command.state == CommandState::Accepted {
                let report = wait_report(command, reason);
                if command.agent_progress.as_ref() != Some(&report.progress)
                    && self.reported_wait.get(&command.id) != Some(&report.progress)
                {
                    self.reported_wait
                        .insert(command.id, report.progress.clone());
                    let (client, runner, id) = (client.clone(), args.id, command.id);
                    let task = lifecycle::spawn(async move {
                        client
                            .observe_agent_report(runner, registration, id, &report)
                            .await?;
                        Ok(())
                    });
                    task.notify_when_finished(&self.changed);
                    self.wait_reports.insert(id, task);
                }
            }
            return Ok(());
        }
        self.reported_wait.remove(&command.id);
        if output_only {
            self.last_output
                .insert(command.id, std::time::Instant::now());
        } else {
            self.recheck_due.remove(&command.id);
        }
        self.observed
            .insert(command.id, (command.clone(), revisions));
        let (client, args, health, readiness) = (
            client.clone(),
            args.clone(),
            health.clone(),
            readiness.clone(),
        );
        let journal = journal.maintenance_lane()?;
        let mut output = Output::new();
        if let Some(live) = self.output.remove(&command.id) {
            output.insert(command.id, live);
        }
        let command = command.clone();
        self.start(scope, move |cancelled| tokio::runtime::Handle::current().block_on(async move {
            let result = tokio::select! {
                biased;
                _ = cancelled => Ok(PassState::Waiting),
                result = Box::pin(async {
                    if let Some(live)=output.get(&command.id).filter(|_|output_only) {
                        return deliver_output(&client,&journal,&args,registration,command,live).await;
                    }
                    process_command(&client,&journal,&args,registration,&health,&readiness,&mut output,command).await
                }) => result,
            };
            (result, output)
        }));
        Ok(())
    }

    fn start(
        &mut self,
        scope: Scope,
        job: impl FnOnce(tokio::sync::oneshot::Receiver<()>) -> Pass + Send + 'static,
    ) {
        let id = scope.command.id;
        let (stop, cancelled) = tokio::sync::oneshot::channel();
        let task = spawn_maintenance(move || job(cancelled));
        task.notify_when_finished(&self.changed);
        self.active.insert(
            id,
            Lane {
                scope,
                task,
                _stop: stop,
            },
        );
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/dispatch/support/impl_Lanes.rs"
));

fn wait_report(
    command: &RunnerCommand,
    reason: policy::Blocker,
) -> factory_protocol::ObserveAgentReport {
    factory_protocol::ObserveAgentReport {
        ownership_epoch: command.ownership_epoch,
        recovery: Some(if reason == policy::Blocker::Session {
            factory_protocol::AgentRecoveryAction::WaitForTurn
        } else {
            factory_protocol::AgentRecoveryAction::WaitForWorktree
        }),
        progress: AgentProgress {
            session_id: command.session_id(),
            message_id: agent_message_id(command.id),
            phase: AgentPhase::Unknown,
            summary: format!(
                "{}; der Runner setzt den Auftrag nach der Freigabe automatisch fort.",
                reason.detail()
            ),
        },
    }
}

#[cfg(test)]
#[path = "../tests/unit/dispatch/tests.rs"]
mod tests;
