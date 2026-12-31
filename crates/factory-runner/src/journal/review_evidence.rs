use super::Record;
use anyhow::{ensure, Context, Result};
use factory_core::*;
use rusqlite::{params, Connection, Transaction};

pub(super) const DDL: &str = "
CREATE TABLE command_review_evidence(
 command_id TEXT PRIMARY KEY REFERENCES commands(id) ON DELETE CASCADE,
 job_kind TEXT NOT NULL CHECK(job_kind IN ('review','integrate')),repository TEXT NOT NULL,
 target_branch TEXT NOT NULL,target_commit TEXT NOT NULL,
 checkpoint_command TEXT,checkpoint_commit TEXT,checkpoint_sha256 TEXT,checkpoint_bytes TEXT,
 test_command TEXT,review_command TEXT,candidate_commit TEXT,exit_code INTEGER,
 removed_started_at TEXT,removed_container TEXT,removed_daemon TEXT,removed_unix_ms TEXT,
 CHECK((removed_started_at IS NULL)=(removed_container IS NULL)),
 CHECK((removed_started_at IS NULL)=(removed_daemon IS NULL)),
 CHECK((removed_started_at IS NULL)=(removed_unix_ms IS NULL)));
";
pub(super) fn save(tx: &Transaction<'_>, record: &Record) -> Result<()> {
    let id = record.command.id.to_string();
    let old = load(tx, record.command.id)?;
    let Some(value) = &record.review else {
        ensure!(
            old.is_none(),
            "Command {id}: stale save would remove review evidence"
        );
        return Ok(());
    };
    if let Some(old) = old {
        ensure!(
            old.job == value.job && old.repository == value.repository,
            "Command {id}: immutable review input changed"
        );
        ensure!(
            old.exit.is_none_or(|v| Some(v) == value.exit)
                && old
                    .removed
                    .as_ref()
                    .is_none_or(|v| Some(v) == value.removed.as_ref()),
            "Command {id}: confirmed review evidence changed"
        );
    }
    let (
        kind,
        target_branch,
        target_commit,
        checkpoint,
        test_command,
        review_command,
        candidate_commit,
    ) = match &value.job {
        ReviewJob::Review {
            checkpoint,
            target_branch,
            target_commit,
            test_command,
        } => (
            "review",
            target_branch,
            target_commit,
            Some(checkpoint),
            Some(test_command),
            None,
            None,
        ),
        ReviewJob::Integrate {
            review_command,
            target_branch,
            target_commit,
            candidate_commit,
        } => (
            "integrate",
            target_branch,
            target_commit,
            None,
            None,
            Some(review_command),
            Some(candidate_commit),
        ),
    };
    let removed = value.removed.as_ref();
    tx.execute("INSERT INTO command_review_evidence VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)
        ON CONFLICT(command_id) DO UPDATE SET exit_code=excluded.exit_code,removed_started_at=excluded.removed_started_at,
        removed_container=excluded.removed_container,removed_daemon=excluded.removed_daemon,removed_unix_ms=excluded.removed_unix_ms",
        params![id,kind,value.repository.to_str().context("Review repository path is not UTF-8")?,target_branch,target_commit,
            checkpoint.map(|v|v.command_id.to_string()),checkpoint.map(|v|&v.commit),checkpoint.map(|v|&v.bundle_sha256),
            checkpoint.map(|v|v.bundle_bytes.to_string()),test_command,review_command.map(|v|v.to_string()),candidate_commit,value.exit,
            removed.map(|v|&v.runtime.started_at),removed.map(|v|&v.runtime.container_id),removed.map(|v|&v.daemon_id),
            removed.map(|v|v.observed_unix_ms.to_string())])?;
    Ok(())
}
pub(super) fn load(
    db: &Connection,
    id: CommandId,
) -> Result<Option<crate::hosting::ReviewEvidence>> {
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM command_review_evidence WHERE command_id=?1)",
        [id.to_string()],
        |r| r.get(0),
    )?;
    if !exists {
        return Ok(None);
    }
    let mut stmt=db.prepare("SELECT job_kind,repository,target_branch,target_commit,checkpoint_command,checkpoint_commit,
        checkpoint_sha256,checkpoint_bytes,test_command,review_command,candidate_commit,exit_code,
        removed_started_at,removed_container,removed_daemon,removed_unix_ms FROM command_review_evidence WHERE command_id=?1")?;
    let mut rows = stmt.query([id.to_string()])?;
    let r = rows.next()?.context("Review evidence disappeared")?;
    let kind: String = r.get(0)?;
    let target_branch = r.get(2)?;
    let target_commit = r.get(3)?;
    let job = match kind.as_str() {
        "review" => ReviewJob::Review {
            target_branch,
            target_commit,
            test_command: r.get(8)?,
            checkpoint: CheckpointImport {
                command_id: r.get::<_, String>(4)?.parse()?,
                commit: r.get(5)?,
                bundle_sha256: r.get(6)?,
                bundle_bytes: r.get::<_, String>(7)?.parse()?,
            },
        },
        "integrate" => ReviewJob::Integrate {
            target_branch,
            target_commit,
            review_command: r.get::<_, String>(9)?.parse()?,
            candidate_commit: r.get(10)?,
        },
        _ => anyhow::bail!("Command {id}: unknown review job; add the matching typed adapter"),
    };
    let removed = if let Some(stream) = r.get::<_, Option<String>>(12)? {
        Some(RemovalProof {
            runtime: RuntimeRef {
                started_at: stream,
                container_id: r.get(13)?,
            },
            daemon_id: r.get(14)?,
            observed_unix_ms: r.get::<_, String>(15)?.parse()?,
        })
    } else {
        None
    };
    Ok(Some(crate::hosting::ReviewEvidence {
        job,
        repository: r.get::<_, String>(1)?.into(),
        exit: r.get(11)?,
        removed,
    }))
}
