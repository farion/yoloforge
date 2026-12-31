/// Repair historical, already reported executions.
/// Existing final archives remain immutable; the normal outbox handles uncertain uploads.
pub(crate) fn backfill_candidate(journal: &Journal) -> Result<Option<Record>> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as u64;
    tokio::task::block_in_place(|| journal.archive_backfill(now))
}

pub(crate) async fn backfill(
    factory: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
) -> Result<crate::maintenance_queues::Step> {
    use crate::maintenance_queues::Step;
    if let Some(record) = backfill_candidate(journal)? {
        let claim = if factory_protocol::directs::is_chat(&record.command)
            || journal.has_conversation_archive(record.command.id)
            || factory_protocol::interactive::background_archive(&record.command)
                && record.archive.finished
        {
            journal.claim_archive(record.command.id)
        } else {
            journal.claim_command(&record.command)
        };
        let Some(_claim) = claim else {
            return Ok(Step::Busy);
        };
        backfill_record(factory, journal, args, registration, record).await?;
        return Ok(Step::Completed);
    }
    Ok(Step::Empty)
}

pub(crate) async fn backfill_record(
    factory: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
    mut record: Record,
) -> Result<()> {
    if record.inputs_purged {
        return Ok(());
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as u64;
    if !record.reported || record.archive.retry_after_ms > now {
        return Ok(());
    }
    let outcome = match crate::setup::effective(args, &record.command) {
        Ok(effective) => {
            match backfill_step(factory, journal, &mut record, &effective, registration).await {
                Ok(done) => archive_decision(journal, &mut record, &effective)
                    .await
                    .map(|_| done),
                Err(error) => Err(error),
            }
        }
        Err(error) => Err(error),
    };
    match outcome {
        Ok(_) => {
            record.archive.retry_after_ms = 0;
            record.archive.backfill_failures = 0;
            record.archive.backfill_error.clear();
        }
        Err(error) => {
            // A rejected page can still be in the in-memory outbox even though
            // its journal transaction rolled back. Retry from the last durable
            // cursor, not by saving that same rejected page a second time.
            record = tokio::task::block_in_place(|| {
                deferred_backfill(journal, record.command.id, now, &error)
            })?;
            if record.archive.retry_after_ms == u64::MAX {
                println!(
                    "Archive imports stopped for {}: session deletion is prepared",
                    record.command.id
                );
            } else {
                eprintln!(
                    "Archive backfill deferred for {}: {}",
                    record.command.id, record.archive.backfill_error
                );
            }
        }
    }
    tokio::task::block_in_place(|| journal.save(&record))?;
    if record.archive.finished
        && record.archive.supplement_scan_complete
        && record
            .archive
            .blobs
            .iter()
            .all(|blob| blob.offset == blob.file.bytes)
    {
        tokio::task::block_in_place(|| journal.remove_conversation_archive(record.command.id))?;
    }
    Ok(())
}

async fn backfill_step(
    factory: &FactoryClient,
    journal: &Journal,
    record: &mut Record,
    args: &Args,
    registration: RegistrationId,
) -> Result<bool> {
    if worker_session_lost(&record.result) {
        return step(factory, journal, record, args, registration).await;
    }
    if journal.has_conversation_archive(record.command.id) {
        return crate::conversation_archive::deliver(factory, journal, record, args, registration)
            .await;
    }
    // Older Runners could close a turn with only a streaming prefix uploaded.
    // Repair the native tail before walking any history. The final-scan cursor
    // records that history has started, so this is not another polling loop.
    if !record.archive.finished && !record.archive.final_scan {
        publish_live_tail(factory, journal, record, args, registration).await?;
    }
    step(factory, journal, record, args, registration).await
}

fn deferred_backfill(
    journal: &Journal,
    id: CommandId,
    now: u64,
    error: &anyhow::Error,
) -> Result<Record> {
    let mut record = journal
        .record(id)?
        .context("Archive backfill command missing")?;
    if error
        .downcast_ref::<factory_protocol::client::ClientError>()
        .is_some_and(factory_protocol::client::ClientError::session_purging)
    {
        record.archive.retry_after_ms = u64::MAX;
        record.archive.backfill_error =
            "Historical imports stopped: session deletion is prepared".into();
        journal.statistics_retire_command(id)?;
        return Ok(record);
    }
    record.archive.backfill_failures = record.archive.backfill_failures.saturating_add(1);
    record.archive.retry_after_ms =
        now.saturating_add(60_000u64 << record.archive.backfill_failures.min(5));
    record.archive.backfill_error = error.to_string().chars().take(240).collect();
    Ok(record)
}
