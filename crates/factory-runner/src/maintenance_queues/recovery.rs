use super::*;
use factory_core::{CommandId, RequestId, SNAPSHOT_RECOVERY_BUDGET_SECS};
use factory_protocol::client::ClientError;

pub(super) async fn step(
    client: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
    review: bool,
    position: usize,
) -> Result<Step> {
    let response = if review {
        client
            .pending_review_snapshot_recoveries(args.id, registration)
            .await
    } else {
        client
            .pending_publication_recoveries(args.id, registration)
            .await
    };
    let candidates: Vec<CommandId> = match response {
        Ok(ids) => ids,
        Err(ClientError::Http {
            status: reqwest::StatusCode::NOT_FOUND,
            ..
        }) => {
            // Rolling upgrades retain the established journal recovery path.
            tokio::time::sleep(Duration::from_secs(3)).await;
            tokio::task::block_in_place(|| {
                if review {
                    crate::publication::review_snapshot_candidate(journal, position)
                } else {
                    crate::publication::recovery_candidate(journal, position)
                }
            })?
            .into_iter()
            .collect()
        }
        Err(error) => return Err(error.into()),
    };
    if candidates.is_empty() {
        return Ok(Step::Empty);
    }
    let mut busy = false;
    for candidate in candidates {
        let Some(_claim) = journal.claim_record(candidate)? else {
            busy = true;
            continue;
        };
        let grant = RequestId::new();
        let recovery = async {
            let acquired = if review {
                client
                    .review_snapshot_recovery(args.id, registration, candidate, grant)
                    .await?
            } else {
                client
                    .publication_recovery(args.id, registration, candidate, grant)
                    .await?
            };
            if !acquired {
                return Ok::<_, anyhow::Error>(false);
            }
            if review {
                let proof = tokio::task::block_in_place(|| {
                    crate::publication::recover_review_snapshot(journal, candidate, grant, args)
                })?;
                client
                    .report_recovered_review_snapshot(args.id, registration, candidate, &proof)
                    .await?;
            } else if let Some(proof) = tokio::task::block_in_place(|| {
                crate::publication::recover_prepared(journal, candidate, grant)
            })? {
                client
                    .report_recovered_publication(args.id, registration, candidate, &proof)
                    .await?;
            } else {
                return Ok(false);
            }
            tokio::task::block_in_place(|| {
                crate::publication::acknowledge_recovery(journal, candidate)
            })?;
            Ok(true)
        };
        let outcome = tokio::time::timeout(
            Duration::from_secs(if review {
                SNAPSHOT_RECOVERY_BUDGET_SECS
            } else {
                8
            }),
            recovery,
        )
        .await;
        if matches!(outcome, Ok(Ok(true))) {
            continue;
        }
        busy = true;
        let error=match outcome {
            Ok(Err(error))=>Some(format!("Wiederherstellung fehlgeschlagen; automatischer Wiederholungsversuch folgt: {error:#}")),
            Err(_)=>Some("Wiederherstellung hat das Zeitlimit überschritten; automatischer Wiederholungsversuch folgt".into()),
            _=>None,
        };
        if let Some(error) = &error {
            eprintln!("Publication recovery {candidate}: {error}");
        }
        if review {
            let _ = tokio::time::timeout(
                Duration::from_secs(4),
                client.release_failed_publication_recovery(
                    args.id,
                    registration,
                    candidate,
                    grant,
                    error.map(|error| error.chars().take(2048).collect()),
                ),
            )
            .await;
        } else {
            let _ = tokio::time::timeout(
                Duration::from_secs(4),
                client.release_publication_recovery(args.id, registration, candidate, grant),
            )
            .await;
        }
    }
    Ok(if busy { Step::Busy } else { Step::Completed })
}
