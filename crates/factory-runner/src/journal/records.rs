//! Current command identity, operational state, and typed domain relations.
use super::{
    archive_outbox, command_inputs, executions, outcomes, question_receipts, review_evidence,
    storage, Record,
};
use anyhow::{ensure, Result};
use factory_core::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction};

fn notice(value: &Option<PublicationNotice>) -> (Option<String>, Option<&'static str>) {
    (
        value.as_ref().map(|v| executions::unsigned(v.unix_ms)),
        value.as_ref().map(|v| match v.outcome {
            PublicationOutcome::Local => "local",
            PublicationOutcome::Managed => "managed",
            PublicationOutcome::Blocked => "blocked",
            PublicationOutcome::NotPublished => "not_published",
        }),
    )
}
fn write_new_root_fields(tx: &Transaction<'_>, record: &Record) -> Result<()> {
    let (time, outcome) = notice(&record.publication_notice);
    tx.execute("UPDATE commands SET ack_request=?2,result_request=?3,runtime_published=?4,draft_reset_verified=?5,
        publication_unix_ms=?6,publication_outcome=?7 WHERE id=?1",params![record.command.id.to_string(),
            record.ack_request.to_string(),record.result_request.to_string(),record.runtime_published,
            record.draft_reset_verified.map(|v|v.to_string()),time,outcome])?;
    Ok(())
}
fn save_domains(tx: &Transaction<'_>, record: &Record) -> Result<()> {
    command_inputs::save(tx, record)?;
    executions::save(tx, record)?;
    outcomes::save(tx, record.command.id, "local", &record.result)?;
    review_evidence::save(tx, record)?;
    question_receipts::save(tx, record)?;
    archive_outbox::save(tx, record)?;
    super::checkpoints::save(tx, record)?;
    super::repositories::save(tx, record)?;
    super::operations::save(tx, record)?;
    super::observations::save(tx, record)?;
    Ok(())
}
pub(super) fn save(tx: &Transaction<'_>, record: &Record, known: bool) -> Result<()> {
    let id = record.command.id.to_string();
    let previous:Option<(String,String,bool,bool,bool,bool)>=tx.query_row(
        "SELECT ack_request,result_request,inputs_purged,reported,target_git_started,runtime_published FROM commands WHERE id=?1",
        [&id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional()?;
    if let Some((ack, result, purged, reported, git_started, runtime_published)) = previous {
        ensure!(
            ack == record.ack_request.to_string() && result == record.result_request.to_string(),
            "Command {id}: immutable request identity changed"
        );
        ensure!(
            !purged || record.inputs_purged,
            "Command {id}: stale save would restore purged input"
        );
        ensure!(
            !reported || record.reported,
            "Command {id}: stale save would lose result acknowledgement"
        );
        ensure!(
            !git_started || record.target_git_started,
            "Command {id}: stale save would lose Git delivery boundary"
        );
        ensure!(
            !runtime_published || record.runtime_published,
            "Command {id}: stale save would lose runtime acknowledgement"
        );
    }
    let written=tx.execute("INSERT INTO commands(id,stream_id,runner_id,ownership_epoch,kind,state,reported,
        inputs_purged,recovery_required,target_git_started,target_git_started_known,ack_request,result_request)
        VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)
        ON CONFLICT(id) DO UPDATE SET state=excluded.state,reported=excluded.reported,
        inputs_purged=excluded.inputs_purged,recovery_required=excluded.recovery_required,
        target_git_started=excluded.target_git_started,
        target_git_started_known=(commands.target_git_started_known OR excluded.target_git_started)
        WHERE commands.stream_id=excluded.stream_id AND commands.runner_id=excluded.runner_id
        AND commands.ownership_epoch=excluded.ownership_epoch AND commands.kind=excluded.kind",params![
        id,record.command.stream_id.to_string(),record.command.runner_id.to_string(),record.command.ownership_epoch as i64,
        storage::kind_str(record.command.kind),storage::state_str(record.command.state),record.reported,record.inputs_purged,
        record.recovery_required,record.target_git_started,known,record.ack_request.to_string(),record.result_request.to_string()])?;
    ensure!(
        written == 1,
        "Command {id}: command ID reused with different journal identity"
    );
    write_new_root_fields(tx, record)?;
    save_domains(tx, record)
}
pub(super) fn load(db: &Connection, id: &str) -> Result<Option<Record>> {
    let header=db.query_row("SELECT inputs_purged,recovery_required,target_git_started,runtime_published,
        ack_request,result_request,reported,draft_reset_verified,publication_unix_ms,publication_outcome
        FROM commands WHERE id=?1",[id],|r|Ok((
        r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get::<_,String>(4)?,r.get::<_,String>(5)?,
        r.get(6)?,r.get::<_,Option<String>>(7)?,r.get::<_,Option<String>>(8)?,r.get::<_,Option<String>>(9)?))).optional()?;
    let Some((
        inputs_purged,
        recovery_required,
        target_git_started,
        runtime_published,
        ack,
        result,
        reported,
        draft,
        time,
        outcome,
    )) = header
    else {
        return Ok(None);
    };
    let command_id = id.parse()?;
    let publication_notice = match (time, outcome) {
        (None, None) => None,
        (Some(t), Some(o)) => Some(PublicationNotice {
            unix_ms: t.parse()?,
            outcome: match o.as_str() {
                "local" => PublicationOutcome::Local,
                "managed" => PublicationOutcome::Managed,
                "blocked" => PublicationOutcome::Blocked,
                "not_published" => PublicationOutcome::NotPublished,
                _ => anyhow::bail!("Command {id}: unknown publication outcome"),
            },
        }),
        _ => anyhow::bail!("Command {id}: incomplete publication evidence"),
    };
    let operations = super::operations::load(db, command_id)?;
    let (question_snapshot, replies) = question_receipts::load(db, command_id)?;
    Ok(Some(Record {
        inputs_purged,
        recovery_required,
        target_git_started,
        runtime_published,
        reported,
        publication_notice,
        ack_request: ack.parse()?,
        result_request: result.parse()?,
        draft_reset_verified: draft.map(|v| v.parse()).transpose()?,
        command: command_inputs::load(db, command_id)?,
        agent: executions::load(db, command_id)?,
        result: outcomes::load(db, command_id, "local")?,
        review: review_evidence::load(db, command_id)?,
        checkpoint: super::checkpoints::load(db, command_id)?,
        repository: super::repositories::load_for_command(db, command_id)?,
        container_actions: operations.controls,
        removals: operations.removals,
        compactions: operations.compactions,
        excerpt: super::observations::load(db, command_id)?,
        archive: archive_outbox::load(db, command_id)?,
        question_snapshot,
        replies,
    }))
}
