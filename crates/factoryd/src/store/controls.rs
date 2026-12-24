use super::*;

fn legacy(raw: &str) -> anyhow::Result<StreamControl> {
    let value:serde_json::Value=serde_json::from_str(raw)?;
    for (object,allowed) in [
        (Some(&value),&["stream_id","request_id","command_id","action","state","summary","previous_status","proof","retry"][..]),
        (value.get("proof"),&["container_id","started_at","frozen","observed_unix_ms"][..]),
        (value.get("retry"),&["previous_request","reason"][..]),
    ] {
        if let Some(object)=object.filter(|value|!value.is_null()) {
            let object=object.as_object().ok_or_else(||anyhow::anyhow!("Expected a stream control object"))?;
            anyhow::ensure!(object.keys().all(|key|allowed.contains(&key.as_str())),
                "Legacy stream control contains unmodeled attributes; migration would lose data");
        }
    }
    Ok(serde_json::from_value(value)?)
}

fn pause_state(state: PauseState) -> &'static str {
    match state {
        PauseState::Requested=>"requested",
        PauseState::HeldBeforeExecution=>"held_before_execution",
        PauseState::InterruptUnverified=>"interrupt_unverified",
        PauseState::SessionInterrupted=>"session_interrupted",
        PauseState::Frozen=>"frozen",
        PauseState::ResumeRequested=>"resume_requested",
        PauseState::Released=>"released",
    }
}

fn read_pause_state(raw: &str) -> pg::Result<PauseState> {
    Ok(match raw {
        "requested"=>PauseState::Requested,
        "held_before_execution"=>PauseState::HeldBeforeExecution,
        "interrupt_unverified"=>PauseState::InterruptUnverified,
        "session_interrupted"=>PauseState::SessionInterrupted,
        "frozen"=>PauseState::Frozen,
        "resume_requested"=>PauseState::ResumeRequested,
        "released"=>PauseState::Released,
        _=>return Err(pg::Error::Conversion),
    })
}

fn control_row(row: &pg::Row) -> pg::Result<StreamControl> {
    let proof=if let Some(container_id)=row.get::<_,Option<String>>("proof_container_id")? {
        Some(ContainmentProof {container_id,started_at:row.get("proof_started_at")?,
            frozen:row.get("proof_frozen")?,
            observed_unix_ms:row.get::<_,String>("proof_observed_ms")?.parse().map_err(|_|pg::Error::Conversion)?})
    } else {None};
    let retry=if let Some(previous)=row.get::<_,Option<String>>("retry_previous_request")? {
        Some(ControlRetry {previous_request:previous.parse().map_err(|_|pg::Error::Conversion)?,
            reason:row.get("retry_reason")?})
    } else {None};
    Ok(StreamControl {
        stream_id:row.get::<_,String>("stream_id")?.parse().map_err(|_|pg::Error::Conversion)?,
        request_id:row.get::<_,String>("request_id")?.parse().map_err(|_|pg::Error::Conversion)?,
        command_id:row.get::<_,Option<String>>("command_id")?
            .map(|id|id.parse().map_err(|_|pg::Error::Conversion)).transpose()?,
        action:match row.get::<_,String>("action")?.as_str() {
            "pause"=>ControlAction::Pause,"resume"=>ControlAction::Resume,_=>return Err(pg::Error::Conversion),
        },
        state:read_pause_state(&row.get::<_,String>("state")?)?,
        summary:row.get("summary")?,
        previous_status:super::relational::read_stream_status(&row.get::<_,String>("previous_status")?)
            .map_err(|_|pg::Error::Conversion)?,
        proof,retry,
    })
}

pub(super) fn query(db: &Connection,suffix: &str,values: impl pg::Params) -> Result<Vec<StreamControl>> {
    let mut statement=db.prepare(&format!("SELECT stream_id,request_id,command_id,action,state,summary,
        previous_status,proof_container_id,proof_started_at,proof_frozen,proof_observed_ms::text AS proof_observed_ms,
        retry_previous_request,retry_reason FROM controls {suffix}"))?;
    Ok(statement.query_map(values,control_row)?.collect::<pg::Result<Vec<_>>>()?)
}

pub(super) fn load(tx: &Transaction<'_>, id: StreamId) -> Result<Option<StreamControl>> {
    Ok(query(tx,"WHERE stream_id=$1",[id.to_string()])?.pop())
}
pub(super) fn holds_execution(state:Option<PauseState>)->bool {
    state.is_some_and(|state|state!=PauseState::Released)
}

#[test]
fn stateless_pause_fences_native_start_and_git_only_publication_without_releasing_ownership() {
    assert!(!holds_execution(None));
    assert!(!holds_execution(Some(PauseState::Released)));
    for state in [PauseState::Requested,PauseState::HeldBeforeExecution,PauseState::InterruptUnverified,
        PauseState::SessionInterrupted,PauseState::Frozen,PauseState::ResumeRequested] {
        assert!(holds_execution(Some(state)));
    }
}

fn write(tx: &Transaction<'_>,control: &StreamControl) -> Result<()> {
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

pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_controls.sql"))?;
    tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE")?;
    let mut after=0u64;
    loop {
        let mut statement=tx.prepare("SELECT rowid,stream_id,data FROM controls
            WHERE rowid>$1 ORDER BY rowid LIMIT 64")?;
        let rows=statement.query_map([after],|row|Ok((row.get::<_,u64>(0)?,
            row.get::<_,String>(1)?,row.get::<_,String>(2)?)))?.collect::<pg::Result<Vec<_>>>()?;
        if rows.is_empty() {break;}
        for (rowid,stream,raw) in rows {
            let control=legacy(&raw).map_err(|error|
                anyhow::anyhow!("Stream control migration blocked at row {rowid}: {error}"))?;
            anyhow::ensure!(control.stream_id.to_string()==stream,
                "Stream control migration blocked: identity mismatch at row {rowid}");
            write(tx,&control).map_err(|error|
                anyhow::anyhow!("Stream control migration write failed at row {rowid}: {error:?}"))?;
            let restored=load(tx,control.stream_id).map_err(|error|
                anyhow::anyhow!("Stream control migration readback failed at row {rowid}: {error:?}"))?;
            anyhow::ensure!(restored==Some(control),
                "Stream control migration blocked: relational round-trip differs at row {rowid}");
            after=rowid;
        }
    }
    tx.execute_batch("ALTER TABLE controls ALTER COLUMN request_id SET NOT NULL,
        ALTER COLUMN action SET NOT NULL,ALTER COLUMN state SET NOT NULL,ALTER COLUMN summary SET NOT NULL,
        ALTER COLUMN previous_status SET NOT NULL,DROP COLUMN data")?;
    Ok(())
}
fn save(tx: &Transaction<'_>, control: &StreamControl) -> Result<()> {
    write(tx,control)?;
    event(tx, "stream.control", control.stream_id.to_string(), control)?;
    if let Some(command)=control.command_id {super::intent_state::observe(tx,command)?;}
    Ok(())
}

pub(super) fn hold_deleted_intent(tx: &Transaction<'_>, owner: &mut Workstream, command: CommandId) -> Result<()> {
    if load(tx, owner.id)?.is_some_and(|c| c.state != PauseState::Released && c.command_id == Some(command)) {
        return Ok(());
    }
    save(tx, &StreamControl {
        retry: None, action: ControlAction::Pause, proof: None, stream_id: owner.id,
        request_id: RequestId::new(), command_id: Some(command), state: PauseState::Requested,
        summary: "Session closed; stop requested".into(), previous_status: owner.status,
    })?;
    super::work::save_stream(tx, owner, StreamState::Pausing)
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
pub(super) fn completed(tx: &Transaction<'_>, stream: StreamId, command: CommandId) -> Result<()> {
    if let Some(mut control) = load(tx, stream)? {
        if control.command_id == Some(command)
            && !matches!(
                control.state,
                PauseState::Released | PauseState::SessionInterrupted
            )
        {
            control.state = PauseState::InterruptUnverified;
            control.summary =
                "Command completed while stop was requested; process quiescence not verified"
                    .into();
            save(tx, &control)?;
        }
    }
    Ok(())
}
fn interrupted_resume_matches(command:Option<CommandId>,active:Option<&RunnerCommand>)->bool {
    active.is_none_or(|active|Some(active.id)==command
        && active.kind==CommandKind::RunAgent && active.state==CommandState::Accepted)
}

// controls are created only by the manual stream API or by intent deletion.
// Include Reviewer streams as well as implementation streams; deletion and
// termination retain their independent stop protocol.
const INTENT_STREAM_SQL: &str = "SELECT EXISTS(
    SELECT 1 FROM stream_tickets WHERE stream_id=$1
    UNION ALL
    SELECT 1 FROM commands c JOIN command_agents a ON a.command_id=c.id
        WHERE c.stream_id=$1 AND a.review_of IS NOT NULL)";

fn automatic_release_state(control:&StreamControl,active:Option<&RunnerCommand>,internal_stop:bool)->Option<PauseState> {
    if internal_stop {return None;}
    match control.state {
        PauseState::HeldBeforeExecution=>Some(PauseState::Released),
        PauseState::SessionInterrupted if interrupted_resume_matches(control.command_id,active)=>
            Some(PauseState::Released),
        PauseState::Frozen if control.proof.as_ref().is_some_and(|p|p.frozen)
            && active.is_some_and(|c|Some(c.id)==control.command_id
                && c.kind==CommandKind::RunAgent && c.state==CommandState::Accepted)=>
            Some(PauseState::ResumeRequested),
        // Let the owning Runner finish an in-flight stop or report its concrete
        // control error before changing the requested operation.
        _=>None,
    }
}

pub(super) fn release_manual_intent_pauses(tx:&Transaction<'_>,project:Option<ProjectId>)->Result<()> {
    let scope=project.map_or_else(||"TRUE".into(),|id|format!(
        "EXISTS(SELECT 1 FROM streams scoped WHERE scoped.id=controls.stream_id AND scoped.project_id='{id}')"));
    for mut control in query(tx,&format!("WHERE {scope} AND state IN ('held_before_execution','session_interrupted','frozen')
        AND (EXISTS(SELECT 1 FROM stream_tickets st WHERE st.stream_id=controls.stream_id)
            OR EXISTS(SELECT 1 FROM command_agents a JOIN commands c ON c.id=a.command_id
                WHERE c.stream_id=controls.stream_id AND a.review_of IS NOT NULL))"),[])? {
        let internal_stop=super::termination::active(tx,control.stream_id)?
            || control.command_id.map(|id|super::tasks::deletion_stop_requested(tx,id)).transpose()?.unwrap_or(false);
        let active=super::command_storage::select(tx,
            "SELECT id FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted') LIMIT 1",
            [control.stream_id.to_string()])?.pop();
        let Some(state)=automatic_release_state(&control,active.as_ref(),internal_stop) else {continue;};
        control.action=ControlAction::Resume;
        control.request_id=RequestId::new();
        control.retry=None;
        control.state=state;
        control.summary=if state==PauseState::ResumeRequested {
            "Former manual Intent pause released automatically; awaiting owning Runner thaw"
        } else {
            "Former manual Intent pause released automatically; same session continues"
        }.into();
        save(tx,&control)?;
        let mut owner=super::work::stream(tx,control.stream_id)?;
        let status=active.as_ref().map_or(control.previous_status,|c|
            if c.state==CommandState::Pending {StreamState::Queued} else {StreamState::Running});
        super::work::save_stream(tx,&mut owner,status)?;
    }
    Ok(())
}

fn retry_control_transition(mut control: StreamControl, body: &RetryControl) -> Result<StreamControl> {
    if control.state!=PauseState::InterruptUnverified || control.request_id!=body.previous_request
        || control.proof.as_ref()!=Some(&body.expected_proof) {
        return Err(StoreError::WorkConflict);
    }
    control.retry=Some(ControlRetry {previous_request:control.request_id,reason:body.reason.clone()});
    control.request_id=body.request_id;
    control.state=match control.action {ControlAction::Pause=>PauseState::Requested,ControlAction::Resume=>PauseState::ResumeRequested};
    control.summary="Operator requested a new attempt of the same container transition; awaiting runner verification".into();
    Ok(control)
}

impl Store {
    /// Explicit operator retry of the same uncertain freezer transition. Never
    /// adopts a new runtime or releases the command's reservation by itself.
    pub fn retry_control(&self, id: StreamId, body: RetryControl) -> Result<StreamControl> {
        self.mutate(body.request_id,&format!("stream.control.retry/{id}"),&body,
            |tx| Self::retry_control_in(tx,id,&body))
    }
    pub(super) fn retry_control_in(tx: &Transaction<'_>, id: StreamId, body: &RetryControl) -> Result<StreamControl> {
            if super::termination::active(tx,id)? {return Err(StoreError::WorkConflict);}
            line(&body.reason,240)?;
            let mut owner=super::work::stream(tx,id)?;
            if owner.revision!=body.expected_revision {return Err(StoreError::RevisionConflict(owner.revision));}
            let control=load(tx,id)?.ok_or(StoreError::WorkConflict)?;
            let command=super::work::command(tx,control.command_id.ok_or(StoreError::WorkConflict)?,owner.runner_id,owner.ownership_epoch)?;
            if command.state!=CommandState::Accepted || command.kind!=CommandKind::RunAgent || command.stream_id!=id {return Err(StoreError::WorkConflict);}
            let control=retry_control_transition(control,body)?;
            save(tx,&control)?;
            event(tx,"stream.control.retry",id.to_string(),&control)?;
            super::work::save_stream(tx,&mut owner,StreamState::Running)?;
            Ok(control)
    }
    pub fn set_control(&self, id: StreamId, body: SetControl) -> Result<StreamControl> {
        self.mutate(body.request_id,&format!("stream.control/{id}"),&body,
            |tx| Self::set_control_in(tx,id,&body))
    }
    pub(super) fn set_control_in(tx: &Transaction<'_>, id: StreamId, body: &SetControl) -> Result<StreamControl> {
            if super::termination::active(tx,id)? {return Err(StoreError::WorkConflict);}
            if tx.query_row(INTENT_STREAM_SQL,[id.to_string()],|row|row.get::<_,bool>(0))? {
                return Err(StoreError::Invalid("Manual Intent pause and resume are not supported"));
            }
            let mut owner=super::work::stream(tx,id)?;
            if owner.revision!=body.expected_revision {return Err(StoreError::RevisionConflict(owner.revision));}
            let previous=load(tx,id)?;
            let active=super::command_storage::select(tx,
                "SELECT id FROM commands WHERE stream_id=$1 AND state IN ('pending','accepted') LIMIT 1",
                [id.to_string()])?.pop();
            let control=match body.action {
                ControlAction::Pause=>{
                    if let Some(previous)=previous.filter(|c|c.state!=PauseState::Released) {return Ok(previous);}
                    if active.as_ref().is_some_and(|c|c.kind!=CommandKind::RunAgent) {return Err(StoreError::WorkConflict);}
                    StreamControl {retry:None,action:ControlAction::Pause,proof:None,stream_id:id,request_id:body.request_id,command_id:active.as_ref().map(|c|c.id),
                        state:if active.is_some() {PauseState::Requested} else {PauseState::HeldBeforeExecution},
                        summary:if active.is_some() {"Stop requested; awaiting runner"} else {"Scheduling held; no active Factory command"}.into(),previous_status:owner.status}
                },
                ControlAction::Resume=>{
                    let previous=previous.ok_or(StoreError::WorkConflict)?;
                    if !matches!(previous.state,PauseState::HeldBeforeExecution|PauseState::Frozen|PauseState::SessionInterrupted) {return Err(StoreError::WorkConflict);}
                    if previous.state==PauseState::SessionInterrupted
                        && !interrupted_resume_matches(previous.command_id,active.as_ref()) {return Err(StoreError::WorkConflict);}
                    let frozen=previous.state==PauseState::Frozen;
                    if frozen && (previous.proof.as_ref().is_none_or(|p|!p.frozen) || active.as_ref().map(|c|c.id)!=previous.command_id) {return Err(StoreError::WorkConflict);}
                    StreamControl {retry:None,action:ControlAction::Resume,request_id:body.request_id,state:if frozen {PauseState::ResumeRequested}else{PauseState::Released},summary:if frozen {"Thaw requested; awaiting owning runner"}else{"Scheduling released explicitly"}.into(),..previous}
                },
            };
            save(tx,&control)?;
            let status=active.as_ref().map_or(control.previous_status,|c|if c.state==CommandState::Pending {StreamState::Queued} else {StreamState::Running});
            super::work::save_stream(tx,&mut owner,status)?;
            Ok(control)
    }
    pub fn runner_control(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
    ) -> Result<Option<StreamControl>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let command = super::work::command(&tx, id, runner, epoch)?;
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
        let control_error_cleared=body.state!=PauseState::InterruptUnverified && tx.execute("DELETE FROM command_recovery_actions
            WHERE command_id=$1 AND action='control_failure'",[id.to_string()])?>0;
        if cancelled_native_stop_complete(body.state, body.native_session_present,
            super::tasks::deletion_stop_requested(&tx, id)?)
        {
            // A closed owner's unsent prompt or confirmed absent native
            // session cannot keep reserving execution capacity. A normal pause,
            // read error, existing session or contained runtime cannot use this.
            let mut command = command;
            let progress = AgentProgress {
                session_id: command.session_id(), message_id: agent_message_id(id),
                phase: if body.state == PauseState::HeldBeforeExecution {AgentPhase::Failed} else {AgentPhase::Interrupted},
                summary: if body.state == PauseState::HeldBeforeExecution {"Intent closed before prompt submission"}
                    else {"Intent closed; native session is absent and inactive"}.into(),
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
        if control_error_cleared {super::intent_state::observe(&tx,id)?;}
        tx.commit()?;
        Ok(control)
    }
}

fn cancelled_native_stop_complete(state: PauseState, native_session_present: Option<bool>, owner_closed: bool) -> bool {
    owner_closed && (state == PauseState::HeldBeforeExecution
        || state == PauseState::SessionInterrupted && native_session_present == Some(false))
}

#[cfg(test)]
mod relational_tests {
    use super::*;

    #[test]
    fn stateless_closed_owner_releases_a_confirmed_missing_native_session_not_a_normal_pause() {
        for owner_closed in [false,true] {
            for presence in [None,Some(false),Some(true)] {
                assert_eq!(cancelled_native_stop_complete(PauseState::HeldBeforeExecution,presence,owner_closed),owner_closed);
                assert_eq!(cancelled_native_stop_complete(PauseState::SessionInterrupted,presence,owner_closed),
                    owner_closed && presence==Some(false));
                for state in [PauseState::Requested,PauseState::InterruptUnverified,PauseState::Frozen,PauseState::Released] {
                    assert!(!cancelled_native_stop_complete(state,presence,owner_closed));
                }
            }
        }
        let legacy:ReportControl=serde_json::from_value(serde_json::json!({
            "control_request":RequestId::new(),"ownership_epoch":1,
            "state":"session_interrupted","summary":"Paused"
        })).unwrap();
        assert!(legacy.native_session_present.is_none());
    }

    fn example() -> StreamControl {
        StreamControl {
            retry:Some(ControlRetry {previous_request:RequestId::new(),reason:"Retry — same runtime\\n".into()}),
            action:ControlAction::Resume,
            proof:Some(ContainmentProof {container_id:"a".repeat(64),started_at:"2026-12-04T10:00:00Z".into(),
                frozen:false,observed_unix_ms:u64::MAX}),
            stream_id:StreamId::new(),request_id:RequestId::new(),command_id:Some(CommandId::new()),
            state:PauseState::ResumeRequested,summary:"Awaiting thaw verification — keep reservation".into(),
            previous_status:StreamState::WaitingInput,
        }
    }

    #[test]
    fn stateless_chat_admin_retry_restarts_the_same_real_transition_and_fences_stale_proofs() {
        for action in [ControlAction::Pause,ControlAction::Resume] {
            let mut initial=example();
            initial.action=action;
            initial.state=PauseState::InterruptUnverified;
            let body=RetryControl {request_id:RequestId::new(),expected_revision:Revision(9),
                previous_request:initial.request_id,expected_proof:initial.proof.clone().unwrap(),
                reason:"Original Runner reconnected".into()};
            let next=retry_control_transition(initial.clone(),&body).unwrap();
            assert_eq!(next.state,if action==ControlAction::Pause {PauseState::Requested} else {PauseState::ResumeRequested});
            assert_eq!(next.command_id,initial.command_id);
            assert_eq!(next.stream_id,initial.stream_id);
            assert_eq!(next.proof,initial.proof);
            assert_eq!(next.request_id,body.request_id);
            assert_eq!(next.retry.as_ref().unwrap().previous_request,initial.request_id);
            assert!(retry_control_transition(next.clone(),&body).is_err(),
                "Only the durable request receipt may replay; do not dispatch a second transition");
            let mut concurrent=body.clone();
            concurrent.request_id=RequestId::new();
            assert!(retry_control_transition(next,&concurrent).is_err());
            concurrent.previous_request=RequestId::new();
            assert!(retry_control_transition(initial.clone(),&concurrent).is_err());
            concurrent=body.clone();
            concurrent.expected_proof.container_id="b".repeat(64);
            assert!(retry_control_transition(initial.clone(),&concurrent).is_err());
            concurrent=body.clone();
            concurrent.expected_proof.started_at="another runtime".into();
            assert!(retry_control_transition(initial,&concurrent).is_err());
        }
    }

    #[test]
    fn stateless_former_manual_pauses_release_without_replacing_the_execution() {
        let mut control=example();
        let active:RunnerCommand=serde_json::from_value(serde_json::json!({
            "id":control.command_id.unwrap(),"stream_id":control.stream_id,"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
        })).unwrap();
        control.action=ControlAction::Pause;
        control.state=PauseState::HeldBeforeExecution;
        assert_eq!(automatic_release_state(&control,None,false),Some(PauseState::Released));
        assert_eq!(automatic_release_state(&control,None,true),None);
        control.state=PauseState::SessionInterrupted;
        assert_eq!(automatic_release_state(&control,Some(&active),false),Some(PauseState::Released));
        assert_eq!(automatic_release_state(&control,None,false),Some(PauseState::Released));
        assert_eq!(automatic_release_state(&control,Some(&active),true),None);
        control.state=PauseState::Frozen;
        assert_eq!(automatic_release_state(&control,Some(&active),false),None);
        control.proof.as_mut().unwrap().frozen=true;
        assert_eq!(automatic_release_state(&control,Some(&active),false),Some(PauseState::ResumeRequested));
        assert_eq!(automatic_release_state(&control,Some(&active),true),None);
        assert_eq!(automatic_release_state(&control,None,false),None);
        let mut unrelated=active.clone();
        unrelated.id=CommandId::new();
        assert_eq!(automatic_release_state(&control,Some(&unrelated),false),None);
        control.state=PauseState::SessionInterrupted;
        assert_eq!(automatic_release_state(&control,Some(&unrelated),false),None);
        for state in [PauseState::Requested,PauseState::InterruptUnverified,
            PauseState::ResumeRequested,PauseState::Released] {
            control.state=state;
            assert_eq!(automatic_release_state(&control,Some(&active),false),None,
                "Do not replace an in-flight stop, thaw or concrete control error");
        }
    }

    #[test]
    fn stateless_native_resume_preserves_the_original_accepted_command_reservation() {
        let id=CommandId::new();
        let mut active:RunnerCommand=serde_json::from_value(serde_json::json!({
            "id":id,"stream_id":StreamId::new(),"runner_id":RunnerId::new(),
            "ownership_epoch":1,"kind":"run_agent","state":"accepted","created_unix_ms":1
        })).unwrap();
        assert!(interrupted_resume_matches(Some(id),Some(&active)),
            "A native session pause keeps the original command accepted until explicit resume");
        assert!(interrupted_resume_matches(Some(id),None));
        assert!(!interrupted_resume_matches(Some(CommandId::new()),Some(&active)));
        assert!(!interrupted_resume_matches(None,Some(&active)));
        active.kind=CommandKind::PrepareWorkspace;
        assert!(!interrupted_resume_matches(Some(id),Some(&active)));
        active.kind=CommandKind::RunAgent;
        active.state=CommandState::Pending;
        assert!(!interrupted_resume_matches(Some(id),Some(&active)));
    }

    #[test]
    fn stateless_controls_preserve_pause_states_and_legacy_defaults() {
        for state in [PauseState::Requested,PauseState::HeldBeforeExecution,PauseState::InterruptUnverified,
            PauseState::SessionInterrupted,PauseState::Frozen,PauseState::ResumeRequested,PauseState::Released] {
            assert_eq!(read_pause_state(pause_state(state)).unwrap(),state);
        }
        assert!(read_pause_state("unknown").is_err());
        let control=example();
        let mut raw=serde_json::to_value(&control).unwrap();
        assert_eq!(legacy(&raw.to_string()).unwrap(),control);
        for key in ["proof","retry","action"] {raw.as_object_mut().unwrap().remove(key);}
        let decoded=legacy(&raw.to_string()).unwrap();
        assert_eq!(decoded.action,ControlAction::Pause);
        assert_eq!(decoded.proof,None);
        assert_eq!(decoded.retry,None);
    }

    #[test]
    fn stateless_controls_reject_unmodeled_primary_proof_and_retry_attributes() {
        let control=example();
        for path in ["root","proof","retry"] {
            let mut raw=serde_json::to_value(&control).unwrap();
            let object=if path=="root" {&mut raw} else {&mut raw[path]};
            object["unmodeled"]=serde_json::json!({"retain":"original"});
            let original=raw.to_string();
            assert!(legacy(&original).is_err(),"path={path}");
            assert_eq!(raw.to_string(),original);
        }
    }

    fn legacy_database() -> Connection {
        let db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
        db.execute_batch("CREATE TABLE commands(id text PRIMARY KEY);
            CREATE TABLE controls(rowid bigint GENERATED BY DEFAULT AS IDENTITY UNIQUE,
                stream_id text PRIMARY KEY,data text NOT NULL CONSTRAINT controls_data_check CHECK(data IS JSON))").unwrap();
        db
    }

    // Compile-only without explicit database test permission.
    #[test]
    fn relational_controls_migration_retains_proof_retry_identity_and_optional_groups() {
        let mut db=legacy_database();
        let control=example();
        let mut empty=control.clone();
        empty.stream_id=StreamId::new();
        empty.command_id=None;
        empty.proof=None;
        empty.retry=None;
        empty.action=ControlAction::Pause;
        empty.state=PauseState::HeldBeforeExecution;
        db.execute("INSERT INTO commands(id) VALUES($1)",[control.command_id.unwrap().to_string()]).unwrap();
        for (index,value) in [&control,&empty].into_iter().enumerate() {
            db.execute("INSERT INTO controls(rowid,stream_id,data) VALUES($1,$2,$3)",
                params![index+21,value.stream_id.to_string(),serde_json::to_string(value).unwrap()]).unwrap();
        }
        let tx=db.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(query(&db,"ORDER BY rowid",[]).unwrap(),vec![control.clone(),empty.clone()]);
        let rowid:u64=db.query_row("SELECT rowid FROM controls WHERE stream_id=$1",
            [control.stream_id.to_string()],|r|r.get(0)).unwrap();
        assert_eq!(rowid,21);
        let legacy_columns:u64=db.query_row("SELECT count(*) FROM information_schema.columns
            WHERE table_schema=current_schema() AND table_name='controls' AND column_name='data'",[],|r|r.get(0)).unwrap();
        assert_eq!(legacy_columns,0);
        let mut changed=control;
        changed.proof=None;
        changed.retry=None;
        changed.state=PauseState::Released;
        let tx=db.transaction().unwrap();
        write(&tx,&changed).unwrap();
        assert_eq!(load(&tx,changed.stream_id).unwrap(),Some(changed.clone()));
        assert_eq!(load(&tx,empty.stream_id).unwrap(),Some(empty));
        assert!(tx.execute("UPDATE controls SET proof_frozen=true WHERE stream_id=$1",
            [changed.stream_id.to_string()]).is_err(),"A partial containment proof must never be readable");
        // The rejected partial proof intentionally aborts this test transaction.
    }

    #[test]
    fn relational_controls_migration_rolls_back_unknown_nested_attributes_and_wrong_identity() {
        for wrong_identity in [false,true] {
            let mut db=legacy_database();
            let control=example();
            db.execute("INSERT INTO commands(id) VALUES($1)",[control.command_id.unwrap().to_string()]).unwrap();
            let mut raw=serde_json::to_value(&control).unwrap();
            if wrong_identity {raw["stream_id"]=serde_json::json!(StreamId::new());}
            else {raw["proof"]["extra"]=serde_json::json!({"must":"survive"});}
            let original=raw.to_string();
            db.execute("INSERT INTO controls(stream_id,data) VALUES($1,$2)",
                params![control.stream_id.to_string(),original]).unwrap();
            {
                let tx=db.transaction().unwrap();
                assert!(migrate(&tx).is_err());
            }
            let restored:String=db.query_row("SELECT data FROM controls WHERE stream_id=$1",
                [control.stream_id.to_string()],|r|r.get(0)).unwrap();
            assert_eq!(restored,original);
        }
    }
}
