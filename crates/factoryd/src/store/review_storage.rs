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
mod tests {
    use super::*;

    fn review(checkpoint: CommandId) -> ReviewJob {
        ReviewJob::Review {
            checkpoint:CheckpointImport {command_id:checkpoint,commit:"a".repeat(40),
                bundle_sha256:"b".repeat(64),bundle_bytes:u64::MAX},
            target_branch:"main".into(),target_commit:"c".repeat(40),
            test_command:"cargo test --locked\n# Original λ and literal \\u0000".into(),
        }
    }

    fn integrate(command: CommandId) -> ReviewJob {
        ReviewJob::Integrate {review_command:command,target_branch:"main".into(),
            target_commit:"c".repeat(40),candidate_commit:"d".repeat(40)}
    }

    fn hosted(command: CommandId) -> HostedReview {
        HostedReview {review_command:command,candidate_commit:"d".repeat(40),target_branch:"main".into(),
            publication_branch:format!("yoloforge/review-{command}"),repository:"owner/repo".into(),
            url:"https://github.com/owner/repo/pull/42".into()}
    }

    #[test]
    fn stateless_review_decoders_preserve_variants_and_reject_unmodeled_nested_data() {
        for job in [review(CommandId::new()),integrate(CommandId::new())] {
            assert_eq!(legacy_job(&serde_json::to_string(&job).unwrap()).unwrap(),job);
            let mut raw=serde_json::to_value(&job).unwrap();
            raw["unmodeled"]=serde_json::json!({"retain":"original"});
            assert!(legacy_job(&raw.to_string()).is_err());
        }
        let mut raw=serde_json::to_value(review(CommandId::new())).unwrap();
        raw["checkpoint"]["unmodeled"]=serde_json::json!({"retain":"checkpoint detail"});
        assert!(legacy_job(&raw.to_string()).is_err());
        let mut raw=serde_json::to_value(integrate(CommandId::new())).unwrap();
        raw["checkpoint"]=serde_json::json!({"retain":"wrong-variant detail"});
        assert!(legacy_job(&raw.to_string()).is_err());
        let mut receipt=serde_json::to_value(hosted(CommandId::new())).unwrap();
        receipt["unmodeled"]=serde_json::json!({"retain":"receipt detail"});
        assert!(serde_json::from_value::<HostedReview>(receipt).is_err());
    }

    #[test]
    fn stateless_review_primary_reads_select_only_typed_columns_and_constrained_variants() {
        for columns in [JOB_COLUMNS,HOSTED_COLUMNS] {
            for forbidden in ["json","data","*"] {assert!(!columns.contains(forbidden));}
        }
        let schema=include_str!("../../postgres/071_relational_reviews.sql");
        assert!(schema.contains("kind='review'"));
        assert!(schema.contains("kind='integrate'"));
        assert!(schema.contains("review_command IS NULL AND candidate_commit IS NULL"));
        assert!(schema.contains("checkpoint_bytes IS NULL AND test_command IS NULL"));
        assert!(!schema.contains("json"));
        assert!(!schema.contains("payload"));
    }

    fn legacy_database() -> Connection {
        let db=Connection::open_test(std::path::Path::new(":memory:")).unwrap();
        db.execute_batch("CREATE TABLE commands(id text PRIMARY KEY);
            CREATE TABLE reviews(rowid bigint GENERATED BY DEFAULT AS IDENTITY UNIQUE,
                command_id text PRIMARY KEY REFERENCES commands(id),
                data text NOT NULL CONSTRAINT reviews_data_check CHECK(data IS JSON));
            CREATE TABLE hosted_reviews(rowid bigint GENERATED BY DEFAULT AS IDENTITY UNIQUE,
                command_id text PRIMARY KEY REFERENCES commands(id),
                data text NOT NULL CONSTRAINT hosted_reviews_data_check CHECK(data IS JSON))").unwrap();
        db
    }

    // Compile-only without explicit database test permission.
    #[test]
    fn relational_review_migration_keeps_variants_checkpoint_bytes_receipt_identity_and_rowids() {
        let mut db=legacy_database();
        let checkpoint=CommandId::new();
        let review_id=CommandId::new();
        let integrate_id=CommandId::new();
        let review=review(checkpoint);
        let integrate=integrate(review_id);
        let receipt=hosted(review_id);
        for id in [checkpoint,review_id,integrate_id] {
            db.execute("INSERT INTO commands(id) VALUES($1)",[id.to_string()]).unwrap();
        }
        for (index,(id,job)) in [(review_id,&review),(integrate_id,&integrate)].into_iter().enumerate() {
            db.execute("INSERT INTO reviews(rowid,command_id,data) VALUES($1,$2,$3)",
                params![index+31,id.to_string(),serde_json::to_string(job).unwrap()]).unwrap();
        }
        db.execute("INSERT INTO hosted_reviews(rowid,command_id,data) VALUES(51,$1,$2)",
            params![review_id.to_string(),serde_json::to_string(&receipt).unwrap()]).unwrap();
        let tx=db.transaction().unwrap();
        migrate(&tx).unwrap();
        tx.commit().unwrap();
        assert_eq!(load(&db,review_id).unwrap(),Some(review.clone()));
        assert_eq!(load(&db,integrate_id).unwrap(),Some(integrate));
        assert_eq!(load(&db,CommandId::new()).unwrap(),None);
        assert_eq!(load_hosted(&db,review_id).unwrap(),Some(receipt));
        assert_eq!(load_hosted(&db,integrate_id).unwrap(),None);
        let rowid:u64=db.query_row("SELECT rowid FROM reviews WHERE command_id=$1",
            [review_id.to_string()],|r|r.get(0)).unwrap();
        assert_eq!(rowid,31);
        let rowid:u64=db.query_row("SELECT rowid FROM hosted_reviews WHERE command_id=$1",
            [review_id.to_string()],|r|r.get(0)).unwrap();
        assert_eq!(rowid,51);
        let legacy_columns:u64=db.query_row("SELECT count(*) FROM information_schema.columns
            WHERE table_schema=current_schema() AND table_name IN ('reviews','hosted_reviews')
                AND column_name='data'",[],|r|r.get(0)).unwrap();
        assert_eq!(legacy_columns,0);
        let next=CommandId::new();
        let tx=db.transaction().unwrap();
        tx.execute("INSERT INTO commands(id) VALUES($1)",[next.to_string()]).unwrap();
        insert_job(&tx,next,&review).unwrap();
        insert_hosted(&tx,&hosted(next)).unwrap();
        assert_eq!(load(&tx,next).unwrap(),Some(review));
        assert!(tx.execute("UPDATE reviews SET candidate_commit='invalid-other-variant' WHERE command_id=$1",
            [next.to_string()]).is_err(),"A stored review must not silently acquire integration-only fields");
    }

    #[test]
    fn relational_review_migration_rolls_back_unknown_fields_and_wrong_hosted_identity() {
        for mode in ["job","checkpoint","hosted","identity"] {
            let mut db=legacy_database();
            let id=CommandId::new();
            let checkpoint=CommandId::new();
            for command in [id,checkpoint] {
                db.execute("INSERT INTO commands(id) VALUES($1)",[command.to_string()]).unwrap();
            }
            let mut job=serde_json::to_value(review(checkpoint)).unwrap();
            let mut receipt=serde_json::to_value(hosted(id)).unwrap();
            match mode {
                "job"=>job["unmodeled"]=serde_json::json!({"retain":"original"}),
                "checkpoint"=>job["checkpoint"]["unmodeled"]=serde_json::json!({"retain":"original"}),
                "hosted"=>receipt["unmodeled"]=serde_json::json!({"retain":"original"}),
                _=>receipt["review_command"]=serde_json::json!(CommandId::new()),
            }
            let original_job=job.to_string();
            let original_receipt=receipt.to_string();
            db.execute("INSERT INTO reviews(command_id,data) VALUES($1,$2)",params![id.to_string(),original_job]).unwrap();
            db.execute("INSERT INTO hosted_reviews(command_id,data) VALUES($1,$2)",params![id.to_string(),original_receipt]).unwrap();
            {
                let tx=db.transaction().unwrap();
                assert!(migrate(&tx).is_err());
            }
            let restored:String=db.query_row("SELECT data FROM reviews WHERE command_id=$1",[id.to_string()],|r|r.get(0)).unwrap();
            assert_eq!(restored,original_job);
            let restored:String=db.query_row("SELECT data FROM hosted_reviews WHERE command_id=$1",[id.to_string()],|r|r.get(0)).unwrap();
            assert_eq!(restored,original_receipt);
        }
    }
}
