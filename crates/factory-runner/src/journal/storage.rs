//! Current typed record and standalone operation persistence.
use super::Record;
use anyhow::{ensure, Context, Result};
use factory_core::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use std::{collections::BTreeSet, path::PathBuf};

pub(super) fn kind_str(kind: CommandKind) -> &'static str {
    match kind {
        CommandKind::CheckOpenCode => "check_open_code",
        CommandKind::PrepareWorkspace => "prepare_workspace",
        CommandKind::RunAgent => "run_agent",
        CommandKind::Checkpoint => "checkpoint",
        CommandKind::ReviewCheckpoint => "review_checkpoint",
        CommandKind::IntegrateReview => "integrate_review",
        CommandKind::TargetGit => "target_git",
    }
}

pub(super) fn state_str(state: CommandState) -> &'static str {
    match state {
        CommandState::Pending => "pending",
        CommandState::Accepted => "accepted",
        CommandState::Succeeded => "succeeded",
        CommandState::Failed => "failed",
    }
}

// Require a transaction: header and detail replacement commit together.
pub(super) fn save_record_in(
    db: &Transaction<'_>,
    record: &Record,
    target_git_started_known: bool,
) -> Result<()> {
    super::records::save(db, record, target_git_started_known)
}

pub(super) fn load_record_by_str(db: &Connection, id: &str) -> Result<Option<Record>> {
    if db.is_autocommit() {
        let tx = db.unchecked_transaction()?;
        let record = super::records::load(&tx, id)?;
        tx.commit()?;
        Ok(record)
    } else {
        super::records::load(db, id)
    }
}

pub(super) fn save_purge_receipt(
    db: &Transaction<'_>,
    receipt: &crate::input_purges::Receipt,
) -> Result<()> {
    let key = receipt.job.request_id.to_string();
    if let Some(previous) = load_purge_receipt(db, receipt.job.request_id)? {
        ensure!(
            previous.job == receipt.job,
            "input purge request ID reused with a different immutable manifest"
        );
    }
    db.execute(
        "INSERT INTO input_purge_receipts(request_id,ticket_id,runner_id,complete)
         VALUES(?1,?2,?3,?4)
         ON CONFLICT(request_id) DO UPDATE SET complete=excluded.complete",
        params![
            key,
            receipt.job.ticket_id.to_string(),
            receipt.job.runner_id.to_string(),
            i64::from(receipt.complete)
        ],
    )?;
    db.execute(
        "DELETE FROM input_purge_receipt_commands WHERE request_id=?1",
        [&key],
    )?;
    for (pos, cmd) in receipt.job.commands.iter().enumerate() {
        db.execute(
            "INSERT INTO input_purge_receipt_commands(request_id,position,command_id,root_id,ownership_epoch,may_have_session)
             VALUES(?1,?2,?3,?4,?5,?6)",
            params![key,pos as i64,cmd.id.to_string(),cmd.root.to_string(),
                cmd.ownership_epoch.to_string(),i64::from(cmd.may_have_session)])?;
    }
    db.execute(
        "DELETE FROM input_purge_receipt_verified WHERE request_id=?1",
        [&key],
    )?;
    for root in &receipt.verified_roots {
        db.execute(
            "INSERT INTO input_purge_receipt_verified(request_id,root_id) VALUES(?1,?2)",
            params![key, root.to_string()],
        )?;
    }
    Ok(())
}

pub(super) fn load_purge_receipt(
    db: &Connection,
    request_id: RequestId,
) -> Result<Option<crate::input_purges::Receipt>> {
    let key = request_id.to_string();
    let header: Option<(String, String, i64)> = db
        .query_row(
            "SELECT ticket_id,runner_id,complete FROM input_purge_receipts WHERE request_id=?1",
            [&key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((ticket_id, runner_id, complete)) = header else {
        return Ok(None);
    };
    let mut commands = Vec::new();
    {
        let mut stmt = db.prepare(
            "SELECT command_id,root_id,ownership_epoch,may_have_session FROM input_purge_receipt_commands
             WHERE request_id=?1 ORDER BY position")?;
        for row in stmt.query_map([&key], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })? {
            let (cid, root, epoch, may_have) = row?;
            commands.push(factory_protocol::input_purges::InputPurgeCommand {
                id: cid.parse()?,
                root: root.parse()?,
                ownership_epoch: epoch.parse()?,
                may_have_session: may_have != 0,
            });
        }
    }
    let mut verified_roots = BTreeSet::new();
    {
        let mut stmt = db.prepare(
            "SELECT root_id FROM input_purge_receipt_verified WHERE request_id=?1 ORDER BY root_id",
        )?;
        for row in stmt.query_map([&key], |r| r.get::<_, String>(0))? {
            verified_roots.insert(row?.parse()?);
        }
    }
    Ok(Some(crate::input_purges::Receipt {
        job: factory_protocol::input_purges::InputPurgeJob {
            request_id,
            ticket_id: ticket_id.parse()?,
            runner_id: runner_id.parse()?,
            commands,
        },
        verified_roots,
        complete: complete != 0,
    }))
}

#[path = "storage/publication_git.rs"]
mod publication_git;
#[path = "storage/workspaces.rs"]
mod workspaces;
pub(super) use publication_git::{
    load_publication_by_str, load_target_git, save_publication, save_target_git,
};
pub(super) use workspaces::{load_workspace, save_workspace};
