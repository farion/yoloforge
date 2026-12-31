//! Typed review jobs and immutable hosted-review confirmations.
use super::*;

const JOB_COLUMNS: &str = "kind,target_branch,target_commit,checkpoint_command,checkpoint_commit,
    checkpoint_sha256,checkpoint_bytes::text AS checkpoint_bytes,test_command,review_command,candidate_commit";
const HOSTED_COLUMNS: &str =
    "command_id,candidate_commit,target_branch,publication_branch,repository,url";

fn job_row(row: &pg::Row) -> pg::Result<ReviewJob> {
    Ok(match row.get::<_, String>("kind")?.as_str() {
        "review" => ReviewJob::Review {
            checkpoint: CheckpointImport {
                command_id: row
                    .get::<_, String>("checkpoint_command")?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
                commit: row.get("checkpoint_commit")?,
                bundle_sha256: row.get("checkpoint_sha256")?,
                bundle_bytes: row
                    .get::<_, String>("checkpoint_bytes")?
                    .parse()
                    .map_err(|_| pg::Error::Conversion)?,
            },
            target_branch: row.get("target_branch")?,
            target_commit: row.get("target_commit")?,
            test_command: row.get("test_command")?,
        },
        "integrate" => ReviewJob::Integrate {
            review_command: row
                .get::<_, String>("review_command")?
                .parse()
                .map_err(|_| pg::Error::Conversion)?,
            target_branch: row.get("target_branch")?,
            target_commit: row.get("target_commit")?,
            candidate_commit: row.get("candidate_commit")?,
        },
        _ => return Err(pg::Error::Conversion),
    })
}

pub(super) fn load(db: &Connection, id: CommandId) -> Result<Option<ReviewJob>> {
    Ok(db
        .query_row(
            &format!("SELECT {JOB_COLUMNS} FROM reviews WHERE command_id=$1"),
            [id.to_string()],
            job_row,
        )
        .optional()?)
}

fn job_values(id: CommandId, job: &ReviewJob) -> Vec<pg::Value> {
    let (kind, branch, target, checkpoint, test, review, candidate) = match job {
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
    params![
        id.to_string(),
        kind,
        branch,
        target,
        checkpoint.map(|c| c.command_id.to_string()),
        checkpoint.map(|c| c.commit.clone()),
        checkpoint.map(|c| c.bundle_sha256.clone()),
        checkpoint.map(|c| c.bundle_bytes),
        test,
        review.map(ToString::to_string),
        candidate
    ]
}

pub(super) fn insert_job(tx: &Transaction<'_>, id: CommandId, job: &ReviewJob) -> Result<()> {
    tx.execute("INSERT INTO reviews(command_id,kind,target_branch,target_commit,checkpoint_command,
        checkpoint_commit,checkpoint_sha256,checkpoint_bytes,test_command,review_command,candidate_commit)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",job_values(id,job))?;
    Ok(())
}

fn hosted_row(row: &pg::Row) -> pg::Result<HostedReview> {
    Ok(HostedReview {
        review_command: row
            .get::<_, String>("command_id")?
            .parse()
            .map_err(|_| pg::Error::Conversion)?,
        candidate_commit: row.get("candidate_commit")?,
        target_branch: row.get("target_branch")?,
        publication_branch: row.get("publication_branch")?,
        repository: row.get("repository")?,
        url: row.get("url")?,
    })
}

pub(super) fn load_hosted(db: &Connection, id: CommandId) -> Result<Option<HostedReview>> {
    Ok(db
        .query_row(
            &format!("SELECT {HOSTED_COLUMNS} FROM hosted_reviews WHERE command_id=$1"),
            [id.to_string()],
            hosted_row,
        )
        .optional()?)
}

fn hosted_values(value: &HostedReview) -> Vec<pg::Value> {
    params![
        value.review_command.to_string(),
        value.candidate_commit,
        value.target_branch,
        value.publication_branch,
        value.repository,
        value.url
    ]
}

pub(super) fn insert_hosted(tx: &Transaction<'_>, value: &HostedReview) -> Result<()> {
    tx.execute("INSERT INTO hosted_reviews(command_id,candidate_commit,target_branch,publication_branch,repository,url)
        VALUES($1,$2,$3,$4,$5,$6)",hosted_values(value))?;
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/store/review_storage/tests.rs"]
mod tests;
