use super::*;

const COLUMNS: &str = "request_id,command_id,session_id,message_id,reason,revision::text AS revision,state,summary";
const LATEST_SELECTED: &str = "WHERE request_id IN (
    SELECT newest.request_id FROM unnest($1::text[]) selected(command_id)
    CROSS JOIN LATERAL (
        SELECT request_id FROM compactions WHERE command_id=selected.command_id
        ORDER BY rowid DESC NULLS LAST,request_id DESC LIMIT 1
    ) newest) ORDER BY command_id";

fn legacy(raw: &str) -> anyhow::Result<Compaction> {
    let value:serde_json::Value=serde_json::from_str(raw)?;
    let object=value.as_object().ok_or_else(||anyhow::anyhow!("Expected a compaction object"))?;
    anyhow::ensure!(object.keys().all(|key|["request_id","command_id","session_id","message_id",
        "reason","revision","state","summary"].contains(&key.as_str())),
        "Legacy compaction contains unmodeled attributes; migration would lose data");
    Ok(serde_json::from_value(value)?)
}

fn state_name(state: CompactionState) -> &'static str {
    match state {
        CompactionState::Requested=>"requested",
        CompactionState::Admitted=>"admitted",
        CompactionState::Running=>"running",
        CompactionState::Succeeded=>"succeeded",
        CompactionState::Failed=>"failed",
        CompactionState::Rejected=>"rejected",
        CompactionState::Unknown=>"unknown",
        CompactionState::Aborted=>"aborted",
    }
}

fn read_state(raw: &str) -> pg::Result<CompactionState> {
    Ok(match raw {
        "requested"=>CompactionState::Requested,
        "admitted"=>CompactionState::Admitted,
        "running"=>CompactionState::Running,
        "succeeded"=>CompactionState::Succeeded,
        "failed"=>CompactionState::Failed,
        "rejected"=>CompactionState::Rejected,
        "unknown"=>CompactionState::Unknown,
        "aborted"=>CompactionState::Aborted,
        _=>return Err(pg::Error::Conversion),
    })
}

fn compaction_row(row: &pg::Row) -> pg::Result<Compaction> {
    Ok(Compaction {
        request_id:row.get::<_,String>("request_id")?.parse().map_err(|_|pg::Error::Conversion)?,
        command_id:row.get::<_,String>("command_id")?.parse().map_err(|_|pg::Error::Conversion)?,
        session_id:row.get("session_id")?,message_id:row.get("message_id")?,reason:row.get("reason")?,
        revision:Revision(row.get::<_,String>("revision")?.parse().map_err(|_|pg::Error::Conversion)?),
        state:read_state(&row.get::<_,String>("state")?)?,summary:row.get("summary")?,
    })
}

pub(super) fn query(db: &Connection,suffix: &str,values: impl pg::Params) -> Result<Vec<Compaction>> {
    let mut statement=db.prepare(&format!("SELECT {COLUMNS} FROM compactions {suffix}"))?;
    Ok(statement.query_map(values,compaction_row)?.collect::<pg::Result<Vec<_>>>()?)
}

pub(super) fn latest_for_commands(db: &Connection,commands: &[CommandId]) -> Result<Vec<Compaction>> {
    if commands.is_empty() {return Ok(Vec::new());}
    query(db,LATEST_SELECTED,[commands.iter().map(ToString::to_string)
        .collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>()])
}

fn values(value: &Compaction) -> Vec<pg::Value> {
    params![value.request_id.to_string(),value.command_id.to_string(),value.session_id,value.message_id,
        value.reason,value.revision.0,state_name(value.state),value.summary]
}

fn insert(tx: &Transaction<'_>,value: &Compaction) -> Result<()> {
    tx.execute("INSERT INTO compactions(request_id,command_id,session_id,message_id,reason,revision,state,summary)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8)",values(value))?;
    Ok(())
}

fn update(tx: &Transaction<'_>,value: &Compaction,expected: Option<Revision>) -> Result<()> {
    let mut values=values(value);
    values.push(pg::ToValue::to_value(&expected.map(|revision|revision.0)));
    let changed=tx.execute("UPDATE compactions SET session_id=$3,message_id=$4,reason=$5,revision=$6,state=$7,summary=$8
        WHERE request_id=$1 AND command_id=$2 AND ($9::numeric IS NULL OR revision=$9)",values)?;
    if changed!=1 {return Err(StoreError::WorkConflict);}
    Ok(())
}

pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_compactions.sql"))?;
    let mut after=0u64;
    loop {
        let mut statement=tx.prepare("SELECT rowid,request_id,command_id,data FROM compactions
            WHERE rowid>$1 ORDER BY rowid LIMIT 64")?;
        let rows=statement.query_map([after],|row|Ok((row.get::<_,u64>(0)?,row.get::<_,String>(1)?,
            row.get::<_,String>(2)?,row.get::<_,String>(3)?)))?.collect::<pg::Result<Vec<_>>>()?;
        if rows.is_empty() {break;}
        for (rowid,request,command,raw) in rows {
            let value=legacy(&raw).map_err(|error|
                anyhow::anyhow!("Compaction migration blocked at row {rowid}: {error}"))?;
            anyhow::ensure!(value.request_id.to_string()==request && value.command_id.to_string()==command,
                "Compaction migration blocked: identity mismatch at row {rowid}");
            update(tx,&value,None).map_err(|error|
                anyhow::anyhow!("Compaction migration write failed at row {rowid}: {error:?}"))?;
            let restored=query(tx,"WHERE request_id=$1",[request]).map_err(|error|
                anyhow::anyhow!("Compaction migration readback failed at row {rowid}: {error:?}"))?;
            anyhow::ensure!(restored==vec![value],
                "Compaction migration blocked: relational round-trip differs at row {rowid}");
            after=rowid;
        }
    }
    tx.execute_batch("ALTER TABLE compactions ALTER COLUMN session_id SET NOT NULL,
        ALTER COLUMN message_id SET NOT NULL,ALTER COLUMN reason SET NOT NULL,ALTER COLUMN revision SET NOT NULL,
        ALTER COLUMN state SET NOT NULL,ALTER COLUMN summary SET NOT NULL,DROP COLUMN data")?;
    Ok(())
}

pub(super) fn terminate(tx: &Transaction<'_>, id: CommandId) -> Result<()> {
    abort(tx, id, "Runtime wurde entfernt; die laufende Compaction ist abgebrochen.")
}

pub(super) fn native_context_lost(tx: &Transaction<'_>, id: CommandId) -> Result<()> {
    abort(tx, id, "OpenCode-Session fehlt; die Compaction dieser Session ist abgebrochen.")
}

fn abort(tx: &Transaction<'_>, id: CommandId, reason: &str) -> Result<()> {
    if let Some(mut v) = latest(tx, id)?.filter(|v| !v.state.terminal()) {
        let previous=v.revision;
        v.state = CompactionState::Aborted;
        v.revision.0=v.revision.0.checked_add(1).ok_or(StoreError::Internal)?;
        v.summary = reason.into();
        update(tx,&v,Some(previous))?;
        event(tx, "session.compaction", id.to_string(), &v)?;
        super::intent_state::observe(tx,id)?;
    }
    Ok(())
}
pub(super) fn latest(tx: &Transaction<'_>, id: CommandId) -> Result<Option<Compaction>> {
    Ok(query(tx,"WHERE command_id=$1 ORDER BY rowid DESC NULLS LAST,request_id DESC LIMIT 1",
        [id.to_string()])?.pop())
}
impl Store {
    pub fn request_compaction(&self, id: CommandId, body: RequestCompaction) -> Result<Compaction> {
        self.mutate(
            body.request_id,
            &format!("command.compact/{id}"),
            &body,
            |tx| Self::request_compaction_in(tx, id, &body),
        )
    }
    pub(super) fn request_compaction_in(
        tx: &Transaction<'_>,
        id: CommandId,
        body: &RequestCompaction,
    ) -> Result<Compaction> {
        line(&body.reason, 512)?;
        let command=super::command_storage::load(tx,id)?;
        let mut stream = super::work::stream(tx, command.stream_id)?;
        super::token_budgets::admit(
            tx,
            stream.project_id,
            command.agent_spec.as_ref().map_or("", |a| a.role.as_str()),
        )?;
        if stream.revision != body.expected_stream_revision {
            return Err(StoreError::RevisionConflict(stream.revision));
        }
        if command.kind != CommandKind::RunAgent
            || command.state != CommandState::Accepted
            || command.agent_progress.is_none()
            || factory_protocol::directs::startup_step(command.agent_progress.as_ref()).is_some()
            || latest(tx, id)?.is_some_and(|v| !v.state.terminal())
            || super::controls::load(tx, stream.id)?
                .is_some_and(|v| v.state != PauseState::Released)
        {
            return Err(StoreError::WorkConflict);
        }
        let archived:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM archive_status WHERE command_id=$1 AND final_scan_complete)",[id.to_string()],|r|r.get(0))?;
        if archived {
            return Err(StoreError::WorkConflict);
        }
        let value = Compaction {
            request_id: body.request_id,
            command_id: id,
            session_id: command.session_id(),
            message_id: compaction_message_id(body.request_id),
            reason: body.reason.clone(),
            revision: Revision(1),
            state: CompactionState::Requested,
            summary: "Awaiting owning runner".into(),
        };
        insert(tx,&value)?;
        event(tx, "session.compaction", id.to_string(), &value)?;
        super::intent_state::observe(tx,id)?;
        let status = stream.status;
        super::work::save_stream(tx, &mut stream, status)?;
        Ok(value)
    }
    pub fn compaction(&self, id: CommandId) -> Result<Option<Compaction>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM commands WHERE id=$1)",
            [id.to_string()],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(StoreError::NotFound);
        }
        latest(&tx, id)
    }
    pub fn runner_compaction(
        &self,
        runner: RunnerId,
        id: CommandId,
        epoch: u64,
    ) -> Result<Option<Compaction>> {
        let mut db = self.0.read().map_err(|_| StoreError::Internal)?;
        let tx = db.read_transaction()?;
        super::work::command_access(&tx, id, runner, epoch,true)?;
        latest(&tx, id)
    }
    pub fn report_compaction(
        &self,
        runner: RunnerId,
        id: CommandId,
        body: ReportCompaction,
    ) -> Result<Compaction> {
        let mut db = self.0.get().map_err(|_| StoreError::Internal)?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let command = super::work::command(&tx, id, runner, body.ownership_epoch)?;
        let mut value = latest(&tx, id)?.ok_or(StoreError::NotFound)?;
        if value.request_id != body.request_id
            || command.state != CommandState::Accepted
            || matches!(
                body.state,
                CompactionState::Requested | CompactionState::Aborted
            )
        {
            return Err(StoreError::WorkConflict);
        }
        line(&body.summary, 240)?;
        if value.state == body.state && value.summary == body.summary {
            return Ok(value);
        }
        if value.state.terminal()
            || (matches!(
                value.state,
                CompactionState::Running | CompactionState::Admitted
            ) && body.state == CompactionState::Rejected)
            || (value.state == CompactionState::Running && body.state == CompactionState::Admitted)
        {
            return Err(StoreError::WorkConflict);
        }
        value.state = body.state;
        value.summary = body.summary;
        let previous=value.revision;
        value.revision.0=value.revision.0.checked_add(1).ok_or(StoreError::Internal)?;
        update(&tx,&value,Some(previous))?;
        event(&tx, "session.compaction", id.to_string(), &value)?;
        super::intent_state::observe(&tx,id)?;
        tx.commit()?;
        Ok(value)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/compaction/relational_tests.rs"]
mod relational_tests;
