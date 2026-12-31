use super::*;

fn pause_state(state: PauseState) -> &'static str {
    match state {
        PauseState::Requested => "requested",
        PauseState::HeldBeforeExecution => "held_before_execution",
        PauseState::InterruptUnverified => "interrupt_unverified",
        PauseState::SessionInterrupted => "session_interrupted",
        PauseState::Frozen => "frozen",
        PauseState::ResumeRequested => "resume_requested",
        PauseState::Released => "released",
    }
}

fn read_pause_state(raw: &str) -> pg::Result<PauseState> {
    Ok(match raw {
        "requested" => PauseState::Requested,
        "held_before_execution" => PauseState::HeldBeforeExecution,
        "interrupt_unverified" => PauseState::InterruptUnverified,
        "session_interrupted" => PauseState::SessionInterrupted,
        "frozen" => PauseState::Frozen,
        "resume_requested" => PauseState::ResumeRequested,
        "released" => PauseState::Released,
        _ => return Err(pg::Error::Conversion),
    })
}

fn control_row(row: &pg::Row) -> pg::Result<StreamControl> {
    let proof = if let Some(container_id) = row.get::<_, Option<String>>("proof_container_id")? {
        Some(ContainmentProof {
            container_id,
            started_at: row.get("proof_started_at")?,
            frozen: row.get("proof_frozen")?,
            observed_unix_ms: row
                .get::<_, String>("proof_observed_ms")?
                .parse()
                .map_err(|_| pg::Error::Conversion)?,
        })
    } else {
        None
    };
    let retry = if let Some(previous) = row.get::<_, Option<String>>("retry_previous_request")? {
        Some(ControlRetry {
            previous_request: previous.parse().map_err(|_| pg::Error::Conversion)?,
            reason: row.get("retry_reason")?,
        })
    } else {
        None
    };
    Ok(StreamControl {
        stream_id: row
            .get::<_, String>("stream_id")?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
        request_id: row
            .get::<_, String>("request_id")?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
        command_id: row
            .get::<_, Option<String>>("command_id")?
            .map(|id| id.parse().map_err(|_| pg::Error::Conversion))
            .transpose()?,
        action: match row.get::<_, String>("action")?.as_str() {
            "pause" => ControlAction::Pause,
            "resume" => ControlAction::Resume,
            _ => return Err(pg::Error::Conversion),
        },
        state: read_pause_state(&row.get::<_, String>("state")?)?,
        summary: row.get("summary")?,
        previous_status: super::relational::read_stream_status(
            &row.get::<_, String>("previous_status")?,
        )
        .map_err(|_| pg::Error::Conversion)?,
        proof,
        retry,
    })
}

pub(super) fn query(
    db: &Connection,
    suffix: &str,
    values: impl pg::Params,
) -> Result<Vec<StreamControl>> {
    let mut statement=db.prepare(&format!("SELECT stream_id,request_id,command_id,action,state,summary,
        previous_status,proof_container_id,proof_started_at,proof_frozen,proof_observed_ms::text AS proof_observed_ms,
        retry_previous_request,retry_reason FROM controls {suffix}"))?;
    Ok(statement
        .query_map(values, control_row)?
        .collect::<pg::Result<Vec<_>>>()?)
}

pub(super) fn load(tx: &Transaction<'_>, id: StreamId) -> Result<Option<StreamControl>> {
    Ok(query(tx, "WHERE stream_id=$1", [id.to_string()])?.pop())
}
pub(super) fn holds_execution(state: Option<PauseState>) -> bool {
    state.is_some_and(|state| state != PauseState::Released)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/store/controls/support/stateless_pause_fences_native_start_and_git_only_publication_without_releasing_ownership.rs"));

fn write(tx: &Transaction<'_>, control: &StreamControl) -> Result<()> {
    tx.execute("INSERT INTO controls(stream_id,request_id,command_id,action,state,summary,previous_status,
        proof_container_id,proof_started_at,proof_frozen,proof_observed_ms,retry_previous_request,retry_reason)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13) ON CONFLICT(stream_id) DO UPDATE SET
        request_id=EXCLUDED.request_id,command_id=EXCLUDED.command_id,action=EXCLUDED.action,
        state=EXCLUDED.state,summary=EXCLUDED.summary,previous_status=EXCLUDED.previous_status,
        proof_container_id=EXCLUDED.proof_container_id,proof_started_at=EXCLUDED.proof_started_at,
        proof_frozen=EXCLUDED.proof_frozen,proof_observed_ms=EXCLUDED.proof_observed_ms,
        retry_previous_request=EXCLUDED.retry_previous_request,retry_reason=EXCLUDED.retry_reason",
        params![control.stream_id.to_string(),control.request_id.to_string(),control.command_id.map(|id|id.to_string()),
            match control.action {ControlAction::Pause=>"pause",ControlAction::Resume=>"resume"},
            pause_state(control.state),control.summary,super::relational::stream_status(control.previous_status),
            control.proof.as_ref().map(|proof|proof.container_id.clone()),
            control.proof.as_ref().map(|proof|proof.started_at.clone()),
            control.proof.as_ref().map(|proof|proof.frozen),
            control.proof.as_ref().map(|proof|proof.observed_unix_ms),
            control.retry.as_ref().map(|retry|retry.previous_request.to_string()),
            control.retry.as_ref().map(|retry|retry.reason.clone())])?;
    Ok(())
}

fn save(tx: &Transaction<'_>, control: &StreamControl) -> Result<()> {
    write(tx, control)?;
    event(tx, "stream.control", control.stream_id.to_string(), control)?;
    if let Some(command) = control.command_id {
        super::intent_state::observe(tx, command)?;
    }
    Ok(())
}

pub(super) fn hold_deleted_intent(
    tx: &Transaction<'_>,
    owner: &mut Workstream,
    command: CommandId,
) -> Result<()> {
    if load(tx, owner.id)?
        .is_some_and(|c| c.state != PauseState::Released && c.command_id == Some(command))
    {
        return Ok(());
    }
    save(
        tx,
        &StreamControl {
            retry: None,
            action: ControlAction::Pause,
            proof: None,
            stream_id: owner.id,
            request_id: RequestId::new(),
            command_id: Some(command),
            state: PauseState::Requested,
            summary: "Session closed; stop requested".into(),
            previous_status: owner.status,
        },
    )?;
    tx.wake_command_on_commit(owner.runner_id, command);
    super::work::save_stream(tx, owner, StreamState::Pausing)
}
pub(super) fn runner_removed(tx: &Transaction<'_>, id: StreamId) -> Result<()> {
    if let Some(mut control) = load(tx, id)?.filter(|c| c.state != PauseState::Released) {
        control.state = PauseState::Released;
        control.proof = None;
        control.summary = "Runner entfernt; Auftrag abgebrochen.".into();
        save(tx, &control)?;
    }
    Ok(())
}

pub(super) fn termination(tx: &Transaction<'_>, id: StreamId, stopped: bool) -> Result<()> {
    if let Some(mut c) = load(tx, id)? {
        c.state = if stopped {
            PauseState::Released
        } else {
            PauseState::InterruptUnverified
        };
        c.summary = if stopped {
            "Runtime removed; see termination evidence. Scheduling reservation released."
        } else {
            "Runtime termination requested; scheduling remains reserved."
        }
        .into();
        if stopped {
            c.proof = None;
        }
        save(tx, &c)?;
    }
    Ok(())
}
pub(super) fn stream_status(
    tx: &Transaction<'_>,
    id: StreamId,
    fallback: StreamState,
) -> Result<StreamState> {
    Ok(match load(tx, id)?.map(|c| c.state) {
        Some(PauseState::Requested | PauseState::ResumeRequested) => StreamState::Pausing,
        Some(
            PauseState::HeldBeforeExecution | PauseState::Frozen | PauseState::SessionInterrupted,
        ) => StreamState::Paused,
        Some(PauseState::InterruptUnverified) => StreamState::Blocked,
        _ => fallback,
    })
}
pub(super) fn confirmed_chat_stop(command: &RunnerCommand, control: &StreamControl) -> bool {
    factory_protocol::directs::is_chat(command)
        && control.stream_id == command.stream_id
        && control.command_id == Some(command.id)
        && control.action == ControlAction::Pause
        && control.proof.is_none()
        && control.state == PauseState::SessionInterrupted
}

pub(super) fn completed(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<()> {
    if let Some(mut control) = load(tx, command.stream_id)? {
        if control.command_id != Some(command.id) {
            return Ok(());
        }
        if confirmed_chat_stop(command, &control) {
            control.state = PauseState::Released;
            control.summary = "Chat beendet.".into();
            save(tx, &control)?;
        } else if !matches!(
            control.state,
            PauseState::Released | PauseState::SessionInterrupted
        ) {
            control.state = PauseState::InterruptUnverified;
            control.summary =
                "Command completed while stop was requested; process quiescence not verified"
                    .into();
            save(tx, &control)?;
        }
    }
    Ok(())
}
fn interrupted_resume_matches(command: Option<CommandId>, active: Option<&RunnerCommand>) -> bool {
    active.is_none_or(|active| {
        Some(active.id) == command
            && active.kind == CommandKind::RunAgent
            && active.state == CommandState::Accepted
    })
}

// The general stream API excludes Intents. Chat control checks the exact
// Intent, execution and ownership before entering the shared transition.
// Include Reviewer streams as well as implementation streams; deletion and
// termination retain their independent stop protocol.
const INTENT_STREAM_SQL: &str = "SELECT EXISTS(
    SELECT 1 FROM stream_tickets WHERE stream_id=$1
    UNION ALL
    SELECT 1 FROM commands c JOIN command_agents a ON a.command_id=c.id
        WHERE c.stream_id=$1 AND a.review_of IS NOT NULL)";

fn automatic_release_state(
    control: &StreamControl,
    active: Option<&RunnerCommand>,
    internal_stop: bool,
) -> Option<PauseState> {
    if internal_stop {
        return None;
    }
    match control.state {
        PauseState::HeldBeforeExecution => Some(PauseState::Released),
        PauseState::SessionInterrupted
            if interrupted_resume_matches(control.command_id, active) =>
        {
            Some(PauseState::Released)
        }
        PauseState::Frozen
            if control.proof.as_ref().is_some_and(|p| p.frozen)
                && active.is_some_and(|c| {
                    Some(c.id) == control.command_id
                        && c.kind == CommandKind::RunAgent
                        && c.state == CommandState::Accepted
                }) =>
        {
            Some(PauseState::ResumeRequested)
        }
        // Let the owning Runner finish an in-flight stop or report its concrete
        // control error before changing the requested operation.
        _ => None,
    }
}

pub(super) fn release_manual_intent_pauses(
    tx: &Transaction<'_>,
    project: Option<ProjectId>,
) -> Result<()> {
    // Legacy manual pauses have no Chat receipt. The receipt is committed
    // atomically with the control, even when the Runner reports much later.
    let scope=project.map_or_else(||"TRUE".into(),|id|format!(
        "EXISTS(SELECT 1 FROM streams scoped WHERE scoped.id=controls.stream_id AND scoped.project_id='{id}')"));
    for mut control in query(
        tx,
        &format!(
            "WHERE {scope} AND state IN ('held_before_execution','session_interrupted','frozen')
        AND NOT EXISTS(SELECT 1 FROM requests r WHERE r.id=controls.request_id
            AND r.history_kind='ChatAdminMutationReceipt')
        AND (EXISTS(SELECT 1 FROM stream_tickets st WHERE st.stream_id=controls.stream_id)
            OR EXISTS(SELECT 1 FROM command_agents a JOIN commands c ON c.id=a.command_id
                WHERE c.stream_id=controls.stream_id AND a.review_of IS NOT NULL))"
        ),
        [],
    )? {
        let internal_stop = super::termination::active(tx, control.stream_id)?
            || control
                .command_id
                .map(|id| super::tasks::deletion_stop_requested(tx, id))
                .transpose()?
                .unwrap_or(false);
        let active=super::command_storage::select(tx,
            "SELECT id FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted') LIMIT 1",
            [control.stream_id.to_string()])?.pop();
        let Some(state) = automatic_release_state(&control, active.as_ref(), internal_stop) else {
            continue;
        };
        control.action = ControlAction::Resume;
        control.request_id = RequestId::new();
        control.retry = None;
        control.state = state;
        control.summary = if state == PauseState::ResumeRequested {
            "Former manual Intent pause released automatically; awaiting owning Runner thaw"
        } else {
            "Former manual Intent pause released automatically; same session continues"
        }
        .into();
        save(tx, &control)?;
        let mut owner = super::work::stream(tx, control.stream_id)?;
        let status = active.as_ref().map_or(control.previous_status, |c| {
            if c.state == CommandState::Pending {
                StreamState::Queued
            } else {
                StreamState::Running
            }
        });
        super::work::save_stream(tx, &mut owner, status)?;
    }
    Ok(())
}

fn retry_control_transition(
    mut control: StreamControl,
    body: &RetryControl,
) -> Result<StreamControl> {
    if control.state != PauseState::InterruptUnverified
        || control.request_id != body.previous_request
        || control.proof.as_ref() != Some(&body.expected_proof)
    {
        return Err(StoreError::WorkConflict);
    }
    control.retry = Some(ControlRetry {
        previous_request: control.request_id,
        reason: body.reason.clone(),
    });
    control.request_id = body.request_id;
    control.state = match control.action {
        ControlAction::Pause => PauseState::Requested,
        ControlAction::Resume => PauseState::ResumeRequested,
    };
    control.summary="Operator requested a new attempt of the same container transition; awaiting runner verification".into();
    Ok(control)
}

impl Store {
    /// Explicit operator retry of the same uncertain freezer transition. Never
    /// adopts a new runtime or releases the command's reservation by itself.
    pub fn retry_control(&self, id: StreamId, body: RetryControl) -> Result<StreamControl> {
        self.mutate(
            body.request_id,
            &format!("stream.control.retry/{id}"),
            &body,
            |tx| Self::retry_control_in(tx, id, &body),
        )
    }
    pub(super) fn retry_control_in(
        tx: &Transaction<'_>,
        id: StreamId,
        body: &RetryControl,
    ) -> Result<StreamControl> {
        if super::termination::active(tx, id)? {
            return Err(StoreError::WorkConflict);
        }
        line(&body.reason, 240)?;
        let mut owner = super::work::stream(tx, id)?;
        if owner.revision != body.expected_revision {
            return Err(StoreError::RevisionConflict(owner.revision));
        }
        let control = load(tx, id)?.ok_or(StoreError::WorkConflict)?;
        let command = super::work::command(
            tx,
            control.command_id.ok_or(StoreError::WorkConflict)?,
            owner.runner_id,
            owner.ownership_epoch,
        )?;
        if command.state != CommandState::Accepted
            || command.kind != CommandKind::RunAgent
            || command.stream_id != id
        {
            return Err(StoreError::WorkConflict);
        }
        let control = retry_control_transition(control, body)?;
        save(tx, &control)?;
        event(tx, "stream.control.retry", id.to_string(), &control)?;
        super::work::save_stream(tx, &mut owner, StreamState::Running)?;
        Ok(control)
    }
    pub fn set_control(&self, id: StreamId, body: SetControl) -> Result<StreamControl> {
        self.mutate(
            body.request_id,
            &format!("stream.control/{id}"),
            &body,
            |tx| Self::set_control_in(tx, id, &body),
        )
    }
    pub(super) fn set_control_in(
        tx: &Transaction<'_>,
        id: StreamId,
        body: &SetControl,
    ) -> Result<StreamControl> {
        if tx.query_row(INTENT_STREAM_SQL, [id.to_string()], |row| {
            row.get::<_, bool>(0)
        })? {
            return Err(StoreError::Invalid(
                "Manual Intent pause and resume are not supported",
            ));
        }
        Self::apply_stream_control(tx, id, body)
    }
    pub(super) fn apply_stream_control(
        tx: &Transaction<'_>,
        id: StreamId,
        body: &SetControl,
    ) -> Result<StreamControl> {
        if super::termination::active(tx, id)? {
            return Err(StoreError::WorkConflict);
        }
        let mut owner = super::work::stream(tx, id)?;
        if owner.revision != body.expected_revision {
            return Err(StoreError::RevisionConflict(owner.revision));
        }
        let previous = load(tx, id)?;
        let active=super::command_storage::select(tx,
                "SELECT id FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted') LIMIT 1",
                [id.to_string()])?.pop();
        let control = match body.action {
            ControlAction::Pause => {
                if let Some(previous) = previous.filter(|c| c.state != PauseState::Released) {
                    return Ok(previous);
                }
                if active
                    .as_ref()
                    .is_some_and(|c| c.kind != CommandKind::RunAgent)
                {
                    return Err(StoreError::WorkConflict);
                }
                // Pending commands cannot be acknowledged while held and
                // therefore cannot report a Runner pause observation.
                let running = active
                    .as_ref()
                    .is_some_and(|c| c.state == CommandState::Accepted);
                StreamControl {
                    retry: None,
                    action: ControlAction::Pause,
                    proof: None,
                    stream_id: id,
                    request_id: body.request_id,
                    command_id: active.as_ref().map(|c| c.id),
                    state: if running {
                        PauseState::Requested
                    } else {
                        PauseState::HeldBeforeExecution
                    },
                    summary: if running {
                        "Stop requested; awaiting runner"
                    } else {
                        "Scheduling held before execution"
                    }
                    .into(),
                    previous_status: owner.status,
                }
            }
            ControlAction::Resume => {
                let previous = previous.ok_or(StoreError::WorkConflict)?;
                if !matches!(
                    previous.state,
                    PauseState::HeldBeforeExecution
                        | PauseState::Frozen
                        | PauseState::SessionInterrupted
                ) {
                    return Err(StoreError::WorkConflict);
                }
                if previous.state == PauseState::SessionInterrupted
                    && !interrupted_resume_matches(previous.command_id, active.as_ref())
                {
                    return Err(StoreError::WorkConflict);
                }
                let frozen = previous.state == PauseState::Frozen;
                if frozen
                    && (previous.proof.as_ref().is_none_or(|p| !p.frozen)
                        || active.as_ref().map(|c| c.id) != previous.command_id)
                {
                    return Err(StoreError::WorkConflict);
                }
                StreamControl {
                    retry: None,
                    action: ControlAction::Resume,
                    request_id: body.request_id,
                    state: if frozen {
                        PauseState::ResumeRequested
                    } else {
                        PauseState::Released
                    },
                    summary: if frozen {
                        "Thaw requested; awaiting owning runner"
                    } else {
                        "Scheduling released explicitly"
                    }
                    .into(),
                    ..previous
                }
            }
        };
        save(tx, &control)?;
        if let Some(command) = &active {
            tx.wake_command_on_commit(command.runner_id, command.id);
        }
        let status = active.as_ref().map_or(control.previous_status, |c| {
            if c.state == CommandState::Pending {
                StreamState::Queued
            } else {
                StreamState::Running
            }
        });
        super::work::save_stream(tx, &mut owner, status)?;
        Ok(control)
    }
    pub fn runner_control(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
    ) -> Result<Option<StreamControl>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        if !super::work::inventory_access(&db, id, runner, epoch, super::work::Inventory::Control)?
            .1
        {
            return Ok(None);
        }
        let tx = db.read_transaction()?;
        let command = super::work::command_access(&tx, id, runner, epoch, true)?;
        load(&tx, command.stream_id)
    }
    pub fn report_control(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: ReportControl,
    ) -> Result<StreamControl> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let command = super::work::command(&tx, id, runner, body.ownership_epoch)?;
        if super::termination::active(&tx, command.stream_id)? {
            return Err(StoreError::WorkBusy("Runtime termination supersedes this pause observation; reconcile termination first"));
        }
        let mut control = load(&tx, command.stream_id)?.ok_or(StoreError::WorkConflict)?;
        if control.request_id != body.control_request
            || control.command_id != Some(id)
            || command.state != CommandState::Accepted
        {
            return Err(StoreError::WorkOwnership("Control observation was superseded or its command assignment changed; reload the current control"));
        }
        // A lost thaw response is replayable, but cannot reopen a released control.
        if control.state == PauseState::Released {
            if body.state == control.state
                && body.summary == control.summary
                && body.proof == control.proof
            {
                return Ok(control);
            }
            return Err(StoreError::WorkConflict);
        }
        if let Some(proof) = &body.proof {
            if proof.container_id.len() != 64
                || !proof.container_id.bytes().all(|b| b.is_ascii_hexdigit())
                || proof.observed_unix_ms == 0
            {
                return Err(StoreError::Invalid("Invalid containment proof"));
            }
            line(&proof.started_at, 100)?;
            if control.proof.as_ref().is_some_and(|old| {
                old.container_id != proof.container_id || old.started_at != proof.started_at
            }) {
                return Err(StoreError::WorkConflict);
            }
            if control
                .proof
                .as_ref()
                .is_some_and(|old| proof.observed_unix_ms < old.observed_unix_ms)
            {
                return Err(StoreError::WorkConflict);
            }
        }
        let valid = match body.state {
            PauseState::SessionInterrupted => {
                control.action == ControlAction::Pause
                    && body.proof.is_none()
                    && control.proof.is_none()
                    && matches!(
                        control.state,
                        PauseState::Requested
                            | PauseState::InterruptUnverified
                            | PauseState::SessionInterrupted
                    )
            }
            PauseState::InterruptUnverified => body.proof.is_none(),
            PauseState::HeldBeforeExecution => {
                control.action == ControlAction::Pause
                    && body.proof.is_none()
                    && control.proof.is_none()
                    && matches!(
                        control.state,
                        PauseState::Requested | PauseState::HeldBeforeExecution
                    )
            }
            PauseState::Frozen => {
                control.action == ControlAction::Pause
                    && body.proof.as_ref().is_some_and(|p| p.frozen)
            }
            PauseState::Released => {
                control.action == ControlAction::Resume
                    && control.proof.is_some()
                    && body.proof.as_ref().is_some_and(|p| !p.frozen)
            }
            _ => false,
        };
        if !valid {
            return Err(StoreError::WorkConflict);
        }
        line(&body.summary, 240)?;
        // A successful observation of this same control operation resolves
        // only its own error, never an unrelated model/workspace failure.
        let control_error_cleared = body.state != PauseState::InterruptUnverified
            && tx.execute(
                "DELETE FROM command_recovery_actions
            WHERE command_id=$1 AND action='control_failure'",
                [id.to_string()],
            )? > 0;
        if cancelled_native_stop_complete(
            body.state,
            body.native_session_present,
            super::tasks::deletion_stop_requested(&tx, id)?,
        ) {
            // A closed owner's unsent prompt or confirmed absent native
            // session cannot keep reserving execution capacity. A normal pause,
            // read error, existing session or contained runtime cannot use this.
            let mut command = command;
            let progress = AgentProgress {
                session_id: command.session_id(),
                message_id: agent_message_id(id),
                phase: if body.state == PauseState::HeldBeforeExecution {
                    AgentPhase::Failed
                } else {
                    AgentPhase::Interrupted
                },
                summary: if body.state == PauseState::HeldBeforeExecution {
                    "Intent closed before prompt submission"
                } else {
                    "Intent closed; native session is absent and inactive"
                }
                .into(),
            };
            command.state = CommandState::Failed;
            command.agent_progress = Some(progress.clone());
            command.result = Some(CommandOutput::Agent { agent: progress });
            super::work::save_command(&tx, &command, "failed")?;
            control.state = PauseState::Released;
            control.summary = body.summary;
            save(&tx, &control)?;
            let mut owner = super::work::stream(&tx, command.stream_id)?;
            super::work::save_stream(&tx, &mut owner, StreamState::Blocked)?;
            tx.commit()?;
            return Ok(control);
        }
        if control.state != body.state
            || control.summary != body.summary
            || body
                .proof
                .as_ref()
                .is_some_and(|p| control.proof.as_ref() != Some(p))
        {
            let state_changed = control.state != body.state;
            control.state = body.state;
            control.summary = body.summary;
            if body.proof.is_some() {
                control.proof = body.proof;
            }
            save(&tx, &control)?;
            // A fresh observation of the same freezer state must not invalidate
            // an operator's pending resume solely because a heartbeat arrived.
            if state_changed {
                let mut owner = super::work::stream(&tx, command.stream_id)?;
                super::work::save_stream(&tx, &mut owner, StreamState::Running)?;
            }
        }
        if control_error_cleared {
            super::intent_state::observe(&tx, id)?;
        }
        tx.commit()?;
        Ok(control)
    }
}

fn cancelled_native_stop_complete(
    state: PauseState,
    native_session_present: Option<bool>,
    owner_closed: bool,
) -> bool {
    owner_closed
        && (state == PauseState::HeldBeforeExecution
            || state == PauseState::SessionInterrupted && native_session_present == Some(false))
}

#[cfg(test)]
#[path = "../../tests/unit/store/controls/relational_tests.rs"]
mod relational_tests;
