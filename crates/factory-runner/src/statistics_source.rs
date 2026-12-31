//! Independent, incremental source import. Its failure never prevents prompt
//! delivery, command execution or ordinary transcript publication.
use crate::{
    journal::{statistics::Session, Journal},
    Args,
};
use anyhow::{Context, Result};
use factory_core::*;
use factory_opencode::OpenCodeClient;
use factory_protocol::{client::FactoryClient, statistics::ReportNativeStatistics};

fn requires_report(caught_up: u64, active: u64, has_events: bool) -> bool {
    caught_up == 0 || active > 0 || has_events
}

#[derive(Debug)]
struct SnapshotReadFailure(String);
impl std::fmt::Display for SnapshotReadFailure {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(&self.0)
    }
}
impl std::error::Error for SnapshotReadFailure {}

fn snapshot_failure(
    repository: &std::path::Path,
    commit: &str,
    error: anyhow::Error,
) -> anyhow::Error {
    SnapshotReadFailure(format!("Statistik-Snapshot {commit} im Repository {} kann nicht gelesen werden: {error:#}. \
        Der Cursor bleibt erhalten; erneuter Versuch nach einer Änderung des gespeicherten Publikationsstands oder einer Runner-Neuregistrierung.",
        repository.display())).into()
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/unit/statistics_source/support/flush.rs"
));

pub(crate) async fn step(
    factory: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
) -> Result<()> {
    journal.resume_statistics_registration(registration)?;
    journal.statistics_discover()?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis() as u64;
    let Some(session) = journal.statistics_session(now)? else {
        return Ok(());
    };
    if !session.import_error.is_empty() {
        anyhow::ensure!(session.import_registration!=registration.to_string(),
            "Statistics import blocked: {}; cursor and local state retained, automatically rechecking after a source continuation or Factory registration renewal",
            session.import_error);
        journal.statistics_import_resumed(&session.id)?;
    }
    let record = journal
        .record(session.command)?
        .context("Statistics command missing")?;
    if record.inputs_purged {
        journal.statistics_retire_command(session.command)?;
        return Ok(());
    }
    let attempt = async {
        let mut final_progress = false;
        if session.parent.is_none()
            && !session.final_done
            && record.archive.finished
            && record.result.is_some()
            && factory_protocol::statistics::intent_snapshot_allowed(&record.command)
        {
            if let Some(notice) = &record.publication_notice {
                if journal.statistics_can_finalize(record.command.id, notice.unix_ms)? {
                    let progress =
                        finalize(factory, journal, &record, registration, &session).await?;
                    final_progress = progress.is_some();
                    if progress == Some(false) {
                        // Drain the acknowledged snapshot page before native
                        // source retirement or an idle cursor can park it.
                        journal.statistics_progress(
                            &session,
                            &record,
                            session.after,
                            now + 1,
                            &[],
                            session.children_cursor.as_deref(),
                            0,
                        )?;
                        return Ok(());
                    }
                }
            }
        }
        let effective = crate::setup::effective(args, &record.command)?;
        let client = OpenCodeClient::from_registration(
            effective
                .opencode_registration
                .as_ref()
                .context("Statistics registration missing")?,
        )?;
        let page = client.statistics_page(&session.id, session.after).await?;
        let (after, more) = (page.after, page.more);
        // caught_up is advanced only after the Factory receipt and the durable
        // local cursor have succeeded. Announce even an empty new parent once,
        // but an idle sampling clock alone is not a new statistics fact.
        if requires_report(
            session.caught_up,
            page.active_unix_ms,
            !page.events.is_empty(),
        ) {
            let (events, summaries) = tokio::task::block_in_place(|| {
                journal.measure_statistics(&record.command, &page.events)
            })?;
            anyhow::ensure!(
                factory
                    .report_native_statistics(
                        &record.command,
                        registration,
                        &ReportNativeStatistics {
                            ownership_epoch: record.command.ownership_epoch,
                            session_id: session.id.clone(),
                            parent_session_id: session.parent.clone(),
                            observed_unix_ms: page.observed_unix_ms,
                            active_unix_ms: page.active_unix_ms,
                            events,
                            summaries,
                        }
                    )
                    .await?,
                "Native statistics receipt missing"
            );
        }
        drop(page.events);
        let (children, cursor) = client
            .session_children(&session.id, session.children_cursor.as_deref())
            .await?;
        if !more && cursor.is_none() && client.session(&session.id).await?.is_none() {
            // A successful durable log read may outlive its native projection.
            // Flush that last cursor before retiring the absent source. A new
            // command for this session re-enqueues it through the journal.
            journal.statistics_progress(&session, &record, after, now, &children, None, now)?;
            journal.statistics_retired(&session.id)?;
            return Ok(());
        }
        let final_pass = !session.final_done
            && record.archive.finished
            && factory_protocol::statistics::intent_snapshot_allowed(&record.command)
            && record
                .publication_notice
                .as_ref()
                .is_some_and(|notice| session.caught_up < notice.unix_ms || final_progress);
        journal.statistics_progress(
            &session,
            &record,
            after,
            if more || cursor.is_some() || final_pass {
                now + 1
            } else {
                crate::journal::statistics::PARKED
            },
            &children,
            cursor.as_deref(),
            if more { 0 } else { now },
        )?;
        Ok::<_, anyhow::Error>(())
    }
    .await;
    if let Err(error) = &attempt {
        if error
            .downcast_ref::<factory_protocol::client::ClientError>()
            .is_some_and(factory_protocol::client::ClientError::session_purging)
        {
            journal.statistics_retire_command(session.command)?;
            return Ok(());
        }
        if error.is::<SnapshotReadFailure>()
            || matches!(error.downcast_ref::<factory_protocol::client::ClientError>(),
            Some(factory_protocol::client::ClientError::Http {status,code,..})
                if matches!(status.as_u16(),400|403|413) || matches!(code,
                    Some(factory_protocol::ErrorCode::WorkOwnershipChanged|factory_protocol::ErrorCode::WorkTransitionRejected)))
        {
            // FactoryClient has already split every reducible page. Repeating
            // the remaining single scalar measurement cannot repair an ingress
            // limit smaller than the shared contract. Format/assignment
            // rejections likewise need a new source/registration, not a loop.
            journal.statistics_import_blocked(&session.id, registration, &format!("{error:#}"))?;
            return attempt;
        }
        // Keep the durable cursor unchanged, but give other sessions a turn.
        journal.statistics_progress(
            &session,
            &record,
            session.after,
            now + 10_000,
            &[],
            session.children_cursor.as_deref(),
            0,
        )?;
    }
    attempt
}

async fn finalize(
    factory: &FactoryClient,
    journal: &Journal,
    record: &crate::journal::Record,
    registration: RegistrationId,
    session: &Session,
) -> Result<Option<bool>> {
    // This only reads the immutable snapshot already saved by the Intent
    // workflow. No Chat path reaches either the plan or a Git command.
    let Some((repository, commit)) =
        crate::publication::statistics_snapshot(journal, &record.command)?
    else {
        // A failed snapshot can still be recovered by the existing workflow.
        // Do not permanently seal statistics before that recovery completes.
        return Ok(None);
    };
    // A server-side path page cannot repair a missing local immutable object.
    // Validate the actual source first and retain its concrete failure instead
    // of polling the Factory every ten seconds with the same broken snapshot.
    tokio::task::block_in_place(|| {
        crate::workspace::git(
            &repository,
            &["cat-file", "-e", &format!("{commit}^{{tree}}")],
        )
    })
    .map_err(|error| snapshot_failure(&repository, &commit, error))?;
    let boundary = record
        .publication_notice
        .as_ref()
        .context("Statistics publication boundary missing")?
        .unix_ms;
    let page = factory
        .native_statistics_paths(
            &record.command,
            registration,
            &session.final_after,
            boundary,
        )
        .await?;
    if !page.ready {
        return Ok(None);
    }
    let paths = page.paths;
    let mut last = None;
    let mut files = Vec::new();
    let mut size = 0;
    let mut missing = false;
    for path in &paths {
        // Historical captures also include tools working on external temporary
        // files. They remain source facts, never paths in this Git snapshot.
        if !snapshot_path(path) {
            last = Some(path.clone());
            continue;
        }
        let (content, complete) =
            tokio::task::block_in_place(|| -> Result<(Option<Vec<u8>>, bool)> {
                let tree = crate::workspace::git(
                    &repository,
                    &["ls-tree", "-z", &commit, "--", &format!(":(literal){path}")],
                )?;
                let object = match snapshot_entry(&tree)? {
                    SnapshotEntry::Absent => return Ok((None, true)),
                    SnapshotEntry::Unsupported => return Ok((None, false)),
                    SnapshotEntry::Blob(object) => object,
                };
                let length = crate::workspace::git(&repository, &["cat-file", "-s", &object])?
                    .parse::<u64>()?;
                if length > 1024 * 1024 {
                    return Ok((None, false));
                }
                Ok((
                    Some(crate::workspace::statistics_blob(&repository, &object)?),
                    true,
                ))
            })
            .map_err(|error| snapshot_failure(&repository, &commit, error))?;
        let length = content.as_ref().map_or(0, Vec::len);
        if size + length > 1024 * 1024 && !files.is_empty() {
            break;
        }
        let complete = complete && length <= 1024 * 1024;
        size += if complete { length } else { 0 };
        missing |= !complete;
        files.push(factory_core::statistics_native::NativeStatisticFile {
            states: None,
            path: path.clone(),
            before: vec![],
            before_exists: false,
            after_exists: content.is_some() || !complete,
            after: if complete {
                content.unwrap_or_default()
            } else {
                vec![]
            },
            complete,
        });
        last = Some(path.clone());
    }
    if !files.is_empty() {
        let native = vec![factory_core::statistics_native::NativeStatisticEvent {
            sequence: session.final_page + 1,
            origin: record.command.id.to_string(),
            at_ms: record
                .publication_notice
                .as_ref()
                .context("Statistics publication boundary missing")?
                .unix_ms,
            kind: "intent.final".into(),
            tool_id: None,
            wait_id: None,
            message_id: None,
            file_order: record
                .publication_notice
                .as_ref()
                .unwrap()
                .unix_ms
                .saturating_mul(1000)
                + 999,
            missing_files: missing,
            files,
        }];
        let (events, summaries) = journal.measure_statistics(&record.command, &native)?;
        drop(native);
        anyhow::ensure!(
            factory
                .report_native_statistics(
                    &record.command,
                    registration,
                    &ReportNativeStatistics {
                        ownership_epoch: record.command.ownership_epoch,
                        session_id: session.id.clone(),
                        parent_session_id: None,
                        observed_unix_ms: record.publication_notice.as_ref().unwrap().unix_ms,
                        active_unix_ms: 0,
                        events,
                        summaries,
                    }
                )
                .await?,
            "Final statistics receipt missing"
        );
    }
    let done = paths.len() < 64 && last.as_ref() == paths.last();
    journal.statistics_final_progress(
        session,
        last.as_deref().unwrap_or(&session.final_after),
        done,
    )?;
    Ok(Some(done))
}

#[derive(Debug, PartialEq, Eq)]
enum SnapshotEntry {
    Absent,
    Blob(String),
    Unsupported,
}
fn snapshot_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\0')
        && !path.starts_with(['/', '\\'])
        && !path.as_bytes().get(1).is_some_and(|byte| *byte == b':')
        && !path
            .split(['/', '\\'])
            .any(|part| matches!(part, ".." | ".git"))
}
fn snapshot_entry(tree: &str) -> Result<SnapshotEntry> {
    if tree.is_empty() {
        return Ok(SnapshotEntry::Absent);
    }
    let header = tree
        .split_once('\t')
        .context("Invalid statistics tree entry")?
        .0;
    let mut fields = header.split_whitespace();
    let mode = fields.next().context("Missing statistics tree mode")?;
    let kind = fields.next().context("Missing statistics tree kind")?;
    let object = fields.next().context("Missing statistics tree object")?;
    anyhow::ensure!(valid_git_oid(object), "Invalid statistics tree object");
    if kind != "blob" || !matches!(mode, "100644" | "100755") {
        return Ok(SnapshotEntry::Unsupported);
    }
    Ok(SnapshotEntry::Blob(object.into()))
}

#[cfg(test)]
#[path = "../tests/unit/statistics_source/tests.rs"]
mod tests;
