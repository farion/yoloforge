//! Typed review jobs and immutable hosted-review confirmations.
use super::*;

const JOB_COLUMNS: &str = "kind,target_branch,target_commit,checkpoint_command,checkpoint_commit,
    checkpoint_sha256,checkpoint_bytes::text AS checkpoint_bytes,test_command,review_command,candidate_commit";
const HOSTED_COLUMNS: &str = "command_id,candidate_commit,target_branch,publication_branch,repository,url";

fn legacy_job(raw: &str) -> anyhow::Result<ReviewJob> {
    let value:serde_json::Value=serde_json::from_str(raw)?;
    let object=value.as_object().ok_or_else(||anyhow::anyhow!("Expected a review job object"))?;
    let allowed=match object.get("kind").and_then(serde_json::Value::as_str) {
        Some("review")=>&["kind","checkpoint","target_branch","target_commit","test_command"][..],
        Some("integrate")=>&["kind","review_command","target_branch","target_commit","candidate_commit"][..],
        _=>anyhow::bail!("Unknown review job variant"),
    };
    anyhow::ensure!(object.keys().all(|key|allowed.contains(&key.as_str())),
        "Legacy review job contains unmodeled attributes; migration would lose data");
    if let Some(checkpoint)=object.get("checkpoint") {
        let fields=checkpoint.as_object().ok_or_else(||anyhow::anyhow!("Invalid review checkpoint"))?;
        anyhow::ensure!(fields.keys().all(|key|["command_id","commit","bundle_sha256","bundle_bytes"].contains(&key.as_str())),
            "Legacy review checkpoint contains unmodeled attributes");
    }
    Ok(serde_json::from_value(value)?)
}

fn job_row(row: &pg::Row) -> pg::Result<ReviewJob> {
    Ok(match row.get::<_,String>("kind")?.as_str() {
        "review"=>ReviewJob::Review {
            checkpoint:CheckpointImport {
                command_id:row.get::<_,String>("checkpoint_command")?.parse().map_err(|_|pg::Error::Conversion)?,
                commit:row.get("checkpoint_commit")?,bundle_sha256:row.get("checkpoint_sha256")?,
                bundle_bytes:row.get::<_,String>("checkpoint_bytes")?.parse().map_err(|_|pg::Error::Conversion)?,
            },
            target_branch:row.get("target_branch")?,target_commit:row.get("target_commit")?,
            test_command:row.get("test_command")?,
        },
        "integrate"=>ReviewJob::Integrate {
            review_command:row.get::<_,String>("review_command")?.parse().map_err(|_|pg::Error::Conversion)?,
            target_branch:row.get("target_branch")?,target_commit:row.get("target_commit")?,
            candidate_commit:row.get("candidate_commit")?,
        },
        _=>return Err(pg::Error::Conversion),
    })
}

pub(super) fn load(db: &Connection,id: CommandId) -> Result<Option<ReviewJob>> {
    Ok(db.query_row(&format!("SELECT {JOB_COLUMNS} FROM reviews WHERE command_id=$1"),
        [id.to_string()],job_row).optional()?)
}

fn job_values(id: CommandId,job: &ReviewJob) -> Vec<pg::Value> {
    let (kind,branch,target,checkpoint,test,review,candidate)=match job {
        ReviewJob::Review {checkpoint,target_branch,target_commit,test_command} =>
            ("review",target_branch,target_commit,Some(checkpoint),Some(test_command),None,None),
        ReviewJob::Integrate {review_command,target_branch,target_commit,candidate_commit} =>
            ("integrate",target_branch,target_commit,None,None,Some(review_command),Some(candidate_commit)),
    };
    params![id.to_string(),kind,branch,target,checkpoint.map(|c|c.command_id.to_string()),
        checkpoint.map(|c|c.commit.clone()),checkpoint.map(|c|c.bundle_sha256.clone()),
        checkpoint.map(|c|c.bundle_bytes),test,review.map(ToString::to_string),candidate]
}

pub(super) fn insert_job(tx: &Transaction<'_>,id: CommandId,job: &ReviewJob) -> Result<()> {
    tx.execute("INSERT INTO reviews(command_id,kind,target_branch,target_commit,checkpoint_command,
        checkpoint_commit,checkpoint_sha256,checkpoint_bytes,test_command,review_command,candidate_commit)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",job_values(id,job))?;
    Ok(())
}

fn hosted_row(row: &pg::Row) -> pg::Result<HostedReview> {
    Ok(HostedReview {
        review_command:row.get::<_,String>("command_id")?.parse().map_err(|_|pg::Error::Conversion)?,
        candidate_commit:row.get("candidate_commit")?,target_branch:row.get("target_branch")?,
        publication_branch:row.get("publication_branch")?,repository:row.get("repository")?,url:row.get("url")?,
    })
}

pub(super) fn load_hosted(db: &Connection,id: CommandId) -> Result<Option<HostedReview>> {
    Ok(db.query_row(&format!("SELECT {HOSTED_COLUMNS} FROM hosted_reviews WHERE command_id=$1"),
        [id.to_string()],hosted_row).optional()?)
}

fn hosted_values(value: &HostedReview) -> Vec<pg::Value> {
    params![value.review_command.to_string(),value.candidate_commit,value.target_branch,
        value.publication_branch,value.repository,value.url]
}

pub(super) fn insert_hosted(tx: &Transaction<'_>,value: &HostedReview) -> Result<()> {
    tx.execute("INSERT INTO hosted_reviews(command_id,candidate_commit,target_branch,publication_branch,repository,url)
        VALUES($1,$2,$3,$4,$5,$6)",hosted_values(value))?;
    Ok(())
}

pub(super) fn migrate(tx: &Transaction<'_>) -> anyhow::Result<()> {
    tx.execute_batch(include_str!("../../postgres/071_relational_reviews.sql"))?;
    tx.execute_batch("SET CONSTRAINTS ALL IMMEDIATE")?;
    for table in ["reviews","hosted_reviews"] {
        let mut after=0u64;
        loop {
            let mut statement=tx.prepare(&format!("SELECT rowid,command_id,data FROM {table}
                WHERE rowid>$1 ORDER BY rowid LIMIT 64"))?;
            let rows=statement.query_map([after],|row|Ok((row.get::<_,u64>(0)?,
                row.get::<_,String>(1)?,row.get::<_,String>(2)?)))?.collect::<pg::Result<Vec<_>>>()?;
            if rows.is_empty() {break;}
            for (rowid,key,raw) in rows {
                let id=key.parse().map_err(|_|anyhow::anyhow!("Invalid command identity in {table} row {rowid}"))?;
                if table=="reviews" {
                    let job=legacy_job(&raw).map_err(|error|
                        anyhow::anyhow!("Review migration blocked at row {rowid}: {error}"))?;
                    tx.execute("UPDATE reviews SET kind=$2,target_branch=$3,target_commit=$4,checkpoint_command=$5,
                        checkpoint_commit=$6,checkpoint_sha256=$7,checkpoint_bytes=$8,test_command=$9,
                        review_command=$10,candidate_commit=$11 WHERE command_id=$1",job_values(id,&job))?;
                    anyhow::ensure!(load(tx,id).map_err(|e|anyhow::anyhow!("{e:?}"))?==Some(job),
                        "Review migration blocked: relational round-trip differs at row {rowid}");
                } else {
                    // HostedReview already denies unknown fields.
                    let value:HostedReview=serde_json::from_str(&raw)?;
                    anyhow::ensure!(value.review_command==id,
                        "Hosted review migration blocked: identity mismatch at row {rowid}");
                    tx.execute("UPDATE hosted_reviews SET candidate_commit=$2,target_branch=$3,publication_branch=$4,
                        repository=$5,url=$6 WHERE command_id=$1",hosted_values(&value))?;
                    anyhow::ensure!(load_hosted(tx,id).map_err(|e|anyhow::anyhow!("{e:?}"))?==Some(value),
                        "Hosted review migration blocked: relational round-trip differs at row {rowid}");
                }
                after=rowid;
            }
        }
    }
    tx.execute_batch("ALTER TABLE reviews ALTER COLUMN kind SET NOT NULL,
        ALTER COLUMN target_branch SET NOT NULL,ALTER COLUMN target_commit SET NOT NULL,DROP COLUMN data;
        ALTER TABLE hosted_reviews ALTER COLUMN candidate_commit SET NOT NULL,
        ALTER COLUMN target_branch SET NOT NULL,ALTER COLUMN publication_branch SET NOT NULL,
        ALTER COLUMN repository SET NOT NULL,ALTER COLUMN url SET NOT NULL,DROP COLUMN data")?;
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/unit/store/review_storage/tests.rs"]
mod tests;
