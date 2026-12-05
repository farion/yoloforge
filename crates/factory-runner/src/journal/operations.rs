//! Closed native-action receipts. Inputs and later observations are distinct
//! facts; an uncertain attempt cannot be forgotten and submitted a second time.
use super::Record;
use anyhow::{ensure, Context, Result};
use factory_core::*;
use rusqlite::{params, Connection, Transaction};
use std::collections::BTreeMap;

pub(super) const DDL: &str = include_str!("operations.sql");

#[derive(Default)]
pub(super) struct Receipts {
    pub controls: BTreeMap<RequestId,crate::containment::Attempt>,
    pub removals: BTreeMap<RequestId,crate::containment::RemovalAttempt>,
    pub compactions: BTreeMap<RequestId,crate::compaction::Receipt>,
}

fn state(value: CompactionState) -> &'static str {
    match value {
        CompactionState::Requested=>"requested",CompactionState::Admitted=>"admitted",
        CompactionState::Running=>"running",CompactionState::Succeeded=>"succeeded",
        CompactionState::Failed=>"failed",CompactionState::Rejected=>"rejected",
        CompactionState::Unknown=>"unknown",CompactionState::Aborted=>"aborted",
    }
}
fn decode_state(value: String) -> rusqlite::Result<CompactionState> {
    Ok(match value.as_str() {
        "requested"=>CompactionState::Requested,"admitted"=>CompactionState::Admitted,
        "running"=>CompactionState::Running,"succeeded"=>CompactionState::Succeeded,
        "failed"=>CompactionState::Failed,"rejected"=>CompactionState::Rejected,
        "unknown"=>CompactionState::Unknown,"aborted"=>CompactionState::Aborted,
        _=>return Err(rusqlite::Error::InvalidQuery),
    })
}
fn number(raw: String) -> rusqlite::Result<u64> {
    raw.parse().map_err(|_|rusqlite::Error::InvalidQuery)
}

pub(super) fn load(db: &Connection,command: CommandId) -> Result<Receipts> {
    let mut statement=db.prepare("SELECT request_id,kind,control_action,runtime_container,runtime_started_at,
        proof_daemon,proof_observed_ms,compaction_session,compaction_message,compaction_reason,compaction_revision,
        compaction_requested_state,compaction_requested_summary,compaction_attempted,compaction_observed_state
        FROM operation_receipts WHERE command_id=?1 ORDER BY request_id")?;
    let mut rows=statement.query([command.to_string()])?;
    let mut receipts=Receipts::default();
    while let Some(row)=rows.next()? {
        let id: RequestId=row.get::<_,String>(0)?.parse()?;
        match row.get::<_,String>(1)?.as_str() {
            "container_control"=>{
                let action=match row.get::<_,String>(2)?.as_str() {
                    "pause"=>ControlAction::Pause,"resume"=>ControlAction::Resume,
                    _=>anyhow::bail!("Unsupported container-control receipt"),
                };
                receipts.controls.insert(id,crate::containment::Attempt {action});
            }
            "runtime_removal"=>{
                let runtime=RuntimeRef {container_id:row.get(3)?,started_at:row.get(4)?};
                let proof=row.get::<_,Option<String>>(5)?.map(|daemon_id|Ok::<_,rusqlite::Error>(RemovalProof {
                    runtime:runtime.clone(),daemon_id,observed_unix_ms:number(row.get(6)?)?,
                })).transpose()?;
                receipts.removals.insert(id,crate::containment::RemovalAttempt {runtime,proof});
            }
            "compaction"=>{
                receipts.compactions.insert(id,crate::compaction::Receipt {
                    request:Compaction {request_id:id,command_id:command,session_id:row.get(7)?,
                        message_id:row.get(8)?,reason:row.get(9)?,revision:Revision(number(row.get(10)?)?),
                        state:decode_state(row.get(11)?)?,summary:row.get(12)?},
                    attempted:row.get(13)?,state:decode_state(row.get(14)?)?,
                });
            }
            _=>anyhow::bail!("Unsupported operation receipt; install a matching typed adapter"),
        }
    }
    Ok(receipts)
}

pub(super) fn save(tx: &Transaction<'_>,record: &Record) -> Result<()> {
    let old=load(tx,record.command.id)?;
    ensure!(old.controls.keys().all(|id|record.container_actions.contains_key(id))
        && old.removals.keys().all(|id|record.removals.contains_key(id))
        && old.compactions.keys().all(|id|record.compactions.contains_key(id)),
        "A stale save cannot remove operation receipts; reload the committed command before retrying");
    let command=record.command.id.to_string();
    for (id,value) in &record.container_actions {
        if let Some(previous)=old.controls.get(id) {
            ensure!(previous==value,"Container request identity changed");
            continue;
        }
        tx.execute("INSERT INTO operation_receipts(request_id,command_id,kind,control_action)
            VALUES(?1,?2,'container_control',?3)",params![id.to_string(),command,
                match value.action {ControlAction::Pause=>"pause",ControlAction::Resume=>"resume"}])?;
    }
    for (id,value) in &record.removals {
        if let Some(previous)=old.removals.get(id) {
            ensure!(previous.runtime==value.runtime && previous.proof.as_ref().is_none_or(|p|Some(p)==value.proof.as_ref()),
                "Removal request identity or confirmed proof changed");
            if previous==value {continue;}
        }
        ensure!(value.proof.as_ref().is_none_or(|p|p.runtime==value.runtime),
            "Removal proof identifies a different runtime; restore matching evidence before retrying");
        let written=tx.execute("INSERT INTO operation_receipts(request_id,command_id,kind,runtime_container,runtime_started_at,proof_daemon,proof_observed_ms)
            VALUES(?1,?2,'runtime_removal',?3,?4,?5,?6) ON CONFLICT(request_id) DO UPDATE SET
                proof_daemon=excluded.proof_daemon,proof_observed_ms=excluded.proof_observed_ms
            WHERE operation_receipts.command_id=excluded.command_id AND operation_receipts.kind='runtime_removal'
                AND operation_receipts.runtime_container=excluded.runtime_container
                AND operation_receipts.runtime_started_at=excluded.runtime_started_at",
            params![id.to_string(),command,value.runtime.container_id,value.runtime.started_at,
                value.proof.as_ref().map(|p|p.daemon_id.as_str()),value.proof.as_ref().map(|p|p.observed_unix_ms.to_string())])?;
        ensure!(written==1,
            "Removal request {id} belongs to another operation or runtime; restore its original receipt before retrying");
    }
    for (id,value) in &record.compactions {
        ensure!(*id==value.request.request_id && value.request.command_id==record.command.id,
            "Compaction request key or command identity differs");
        if let Some(previous)=old.compactions.get(id) {
            ensure!(previous.request==value.request,"Compaction request inputs changed");
            if previous==value {continue;}
            tx.execute("UPDATE operation_receipts SET compaction_attempted=?1,compaction_observed_state=?2
                WHERE request_id=?3 AND command_id=?4 AND kind='compaction'",
                params![value.attempted,state(value.state),id.to_string(),command])?;
        } else {
            let r=&value.request;
            tx.execute("INSERT INTO operation_receipts(request_id,command_id,kind,
                compaction_session,compaction_message,compaction_reason,compaction_revision,
                compaction_requested_state,compaction_requested_summary,compaction_attempted,compaction_observed_state)
                VALUES(?1,?2,'compaction',?3,?4,?5,?6,?7,?8,?9,?10)",
                params![id.to_string(),command,r.session_id,r.message_id,r.reason,r.revision.0.to_string(),
                    state(r.state),r.summary,value.attempted,state(value.state)])?;
        }
    }
    Ok(())
}

pub(super) fn migrate(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(DDL)?;
    let mut after=String::new();
    loop {
        let mut statement=tx.prepare("SELECT id FROM commands WHERE id>?1 ORDER BY id LIMIT 16")?;
        let ids=statement.query_map([&after],|r|r.get::<_,String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        if ids.is_empty() {break;}
        for id in ids {
            let mut raw=super::storage::load_record_value(tx,&id)?.context("Legacy command record missing")?;
            let record:Record=serde_json::from_value(raw.clone()).with_context(||format!(
                "Unsupported operation receipt in command {id}; add a typed adapter before migration"))?;
            ensure!(record.command.id.to_string()==id,"Operation command identity mismatch: {id}");
            save(tx,&record)?;
            let restored=load(tx,record.command.id)?;
            ensure!(restored.controls==record.container_actions && restored.removals==record.removals
                && restored.compactions==record.compactions,"Operation receipt round-trip differs for command {id}");
            for name in ["container_actions","removals","compactions"] {
                raw.as_object_mut().context("Invalid record")?.remove(name);
            }
            super::storage::replace_record_nodes(tx,&id,&raw)?;
            after=id;
        }
    }
    tx.execute_batch("PRAGMA user_version=16")?;
    Ok(())
}
