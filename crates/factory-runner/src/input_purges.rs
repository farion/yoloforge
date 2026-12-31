use crate::{journal::Journal, Args};
use anyhow::{ensure, Context, Result};
use factory_core::*;
use factory_opencode::OpenCodeClient;
use factory_protocol::{client::FactoryClient, input_purges::*};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
pub(crate) struct Receipt {
    pub(crate) job: InputPurgeJob,
    pub(crate) verified_roots: BTreeSet<CommandId>,
    pub(crate) complete: bool,
}

#[derive(Debug)]
struct PermanentPurgeFailure(&'static str);

impl std::fmt::Display for PermanentPurgeFailure {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(self.0)
    }
}
impl std::error::Error for PermanentPurgeFailure {}

fn require_identity(valid: bool, reason: &'static str) -> Result<()> {
    if valid {
        Ok(())
    } else {
        Err(PermanentPurgeFailure(reason).into())
    }
}

fn deletion_report(result: Result<()>) -> InputPurgeReport {
    match result {
        Ok(()) => InputPurgeReport {
            complete: true,
            blocker: None,
            retryable: true,
        },
        Err(error) => {
            let permanent = error.downcast_ref::<PermanentPurgeFailure>();
            let retryable = permanent.is_none();
            let reason = permanent.map_or_else(|| error.to_string(), ToString::to_string);
            let reason = if [
                "Native Session",
                "Die Session",
                "Runner-Journal",
                "Ursprüngliches Runner-Journal",
                "OpenCode-Endpunkt",
                "OpenCode-Registrierung",
                "Archivcache",
                "Lokale Ausführungsidentität",
                "Löschauftrag",
            ]
            .iter()
            .any(|prefix| reason.starts_with(prefix))
            {
                reason.as_str()
            } else {
                "Runner-Speicher oder ursprüngliche OpenCode-Runtime ist nicht verfügbar"
            };
            let next = if retryable {
                "Factory versucht den Löschauftrag erneut."
            } else {
                "Automatische Löschversuche sind beendet. Mögliche Datenreste wurden nicht als gelöscht bestätigt."
            };
            InputPurgeReport {
                complete: false,
                retryable,
                blocker: Some(format!(
                    "Anhänge konnten nicht vollständig gelöscht werden: {}. {}",
                    reason.chars().take(400).collect::<String>(),
                    next,
                )),
            }
        }
    }
}

fn save(journal: &Journal, receipt: &Receipt) -> Result<()> {
    journal.save_input_purge_receipt(receipt)
}

/// Every destructive step is scoped to an authenticated, durable server manifest.
/// A lost confirmation repeats the receipt, never recreates attachments or a session.
pub(crate) async fn step(
    factory: &FactoryClient,
    journal: &Journal,
    args: &Args,
    registration: RegistrationId,
) -> Result<crate::maintenance_queues::Step> {
    use crate::maintenance_queues::Step;
    let Some(job) = factory
        .pending_input_purges(args.id, registration)
        .await?
        .into_iter()
        .next()
    else {
        return Ok(Step::Empty);
    };
    let roots: BTreeSet<_> = job.commands.iter().map(|item| item.root).collect();
    let Some(_claims) = roots
        .into_iter()
        .map(|root| journal.claim(None, root))
        .collect::<Option<Vec<_>>>()
    else {
        return Ok(Step::Busy);
    };
    let Some(_archive_claims) = job
        .commands
        .iter()
        .map(|item| journal.claim_archive(item.id))
        .collect::<Option<Vec<_>>>()
    else {
        return Ok(Step::Busy);
    };
    let request = job.request_id;
    let result = discard(journal, args, job).await;
    if let Err(error) = &result {
        eprintln!("Input purge {request} failed: {error:#}");
    }
    let report = deletion_report(result);
    factory
        .report_input_purge(args.id, registration, request, &report)
        .await?;
    Ok(Step::Completed)
}

async fn discard(journal: &Journal, args: &Args, job: InputPurgeJob) -> Result<()> {
    require_identity(
        job.runner_id == args.id,
        "Löschauftrag gehört zu einem anderen Runner",
    )?;
    let mut receipt = if let Some(receipt) = journal.input_purge_receipt(job.request_id)? {
        require_identity(
            receipt.job == job,
            "Löschauftrag wurde nachträglich verändert",
        )?;
        receipt
    } else {
        Receipt {
            job,
            verified_roots: BTreeSet::new(),
            complete: false,
        }
    };
    tokio::task::block_in_place(|| save(journal, &receipt))?;
    if !receipt.complete {
        for item in &receipt.job.commands {
            let Some(mut record) = tokio::task::block_in_place(|| journal.record(item.id))? else {
                require_identity(!item.may_have_session, "Ursprüngliches Runner-Journal fehlt; Session und Arbeitsbereich können nicht sicher zugeordnet werden")?;
                continue;
            };
            require_identity(
                !record.recovery_required
                    && record.command.runner_id == args.id
                    && record.command.id == item.id
                    && record.command.session_root() == item.root
                    && record.command.ownership_epoch == item.ownership_epoch,
                "Lokale Ausführungsidentität stimmt nicht mit dem Löschauftrag überein",
            )?;
            // The authenticated manifest is issued only for server-terminal commands.
            // A lost old result receipt must not block unrelated work while purge retries.
            if !record.reported {
                record.reported = true;
                tokio::task::block_in_place(|| journal.save(&record))?;
            }
            if record.inputs_purged {
                continue;
            }
            let effective = crate::setup::effective(args, &record.command)?;
            if let Some(execution) = &record.agent {
                if !receipt.verified_roots.contains(&item.root) {
                    let api = OpenCodeClient::from_registration(effective.opencode_registration.as_ref()
                        .ok_or(PermanentPurgeFailure("OpenCode-Registrierung fehlt; die ursprüngliche Runtime-Zuordnung fehlt"))?)?;
                    require_identity(
                        api.endpoint() == execution.endpoint,
                        "OpenCode-Endpunkt wurde ersetzt; ursprüngliche Runtime-Zuordnung fehlt",
                    )?;
                    let id = record.command.session_id();
                    if let Some(session) = api.session(&id).await? {
                        require_identity(
                            session["id"] == id
                                && session["metadata"]["factory_command"] == item.root.to_string()
                                && session["location"]["directory"] == execution.workspace.path,
                            "Native Session gehört nicht zur protokollierten Ausführung",
                        )?;
                        ensure!(
                            !api.active(&id).await?,
                            "Native Session ist noch aktiv; zuerst beenden"
                        );
                        for kind in ["inbox", "form", "permission"] {
                            ensure!(api.session_items(&id, kind).await?.as_array().is_some_and(|items| items.is_empty()),
                                "Native Session hat noch offene Eingaben; zuerst klären oder abbrechen");
                        }
                        api.ensure_no_session_children(&id).await?;
                        // Persist verification before deletion: replay after a lost response sees absence.
                        receipt.verified_roots.insert(item.root);
                        tokio::task::block_in_place(|| save(journal, &receipt))?;
                        api.delete_session(&id).await?;
                    } else {
                        receipt.verified_roots.insert(item.root);
                        tokio::task::block_in_place(|| save(journal, &receipt))?;
                    }
                } else {
                    // A verification marker is not a deletion receipt. Always confirm absence.
                    let api = OpenCodeClient::from_registration(
                        effective
                            .opencode_registration
                            .as_ref()
                            .ok_or(PermanentPurgeFailure("OpenCode-Registrierung fehlt"))?,
                    )?;
                    require_identity(
                        api.endpoint() == execution.endpoint,
                        "OpenCode-Endpunkt wurde ersetzt",
                    )?;
                    let id = record.command.session_id();
                    if let Some(session) = api.session(&id).await? {
                        require_identity(
                            session["metadata"]["factory_command"] == item.root.to_string()
                                && session["location"]["directory"] == execution.workspace.path,
                            "Native Session gehört nicht mehr zur protokollierten Ausführung",
                        )?;
                        ensure!(
                            !api.active(&id).await?,
                            "Native Session ist noch aktiv; zuerst beenden"
                        );
                        for kind in ["inbox", "form", "permission"] {
                            ensure!(
                                api.session_items(&id, kind)
                                    .await?
                                    .as_array()
                                    .is_some_and(|items| items.is_empty()),
                                "Native Session hat seit dem Löschversuch neue offene Eingaben"
                            );
                        }
                        api.ensure_no_session_children(&id).await?;
                        api.delete_session(&id).await?;
                    }
                }
                tokio::task::block_in_place(|| {
                    crate::input_files::cleanup(Path::new(&execution.workspace.path), item.id)
                })?;
            }
            tokio::task::block_in_place(|| purge_spool(&effective, item.id))?;
            tokio::task::block_in_place(|| journal.remove_conversation_archive(item.id))?;
        }
        tokio::task::block_in_place(|| {
            journal.db.execute_batch("PRAGMA secure_delete=ON;")?;
            for item in &receipt.job.commands {
                let Some(record) = journal.record(item.id)? else {
                    continue;
                };
                let mut value = serde_json::to_value(&record)?;
                redact_input_attachments(&mut value);
                // Follow-up payloads are typed PromptFiles; their original bytes must not
                // survive as base64 in the write-ahead record.
                if value["agent"].is_object() {
                    value["agent"]["input_batches"] = serde_json::json!({});
                }
                let mut record: crate::journal::Record = serde_json::from_value(value)?;
                record.inputs_purged = true;
                record.reported = true;
                record.archive.finished = true;
                record.archive.supplement_scan_complete = true;
                record.archive.native_archived = true;
                record.archive.blobs.clear();
                if let Some(execution) = &mut record.agent {
                    execution.input_batches.clear();
                    execution.inputs_cleaned = true;
                }
                journal.save(&record)?;
            }
            receipt.complete = true;
            save(journal, &receipt)
        })?;
    }
    // Secure deletion overwrites the released cells during the actual scoped
    // mutation. Only retire its WAL afterwards; never rebuild the entire journal
    // under the process-wide writer mutex for every deleted Intent.
    tokio::task::block_in_place(|| compact(journal))
}

fn compact(journal: &Journal) -> Result<()> {
    // Do not wait for readers or another lane's writer. An incomplete checkpoint
    // keeps the deletion receipt pending and is retried on its existing schedule.
    journal.db.busy_timeout(std::time::Duration::ZERO)?;
    let result = journal
        .db
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
            row.get::<_, u32>(0)
        });
    journal.db.busy_timeout(std::time::Duration::from_secs(3))?;
    let busy = result?;
    ensure!(
        busy == 0,
        "Runner-Journal wird noch gelesen; Leser schließen und Löschung erneut bestätigen lassen"
    );
    Ok(())
}

fn purge_spool(args: &Args, command: CommandId) -> Result<()> {
    let journal = args
        .journal
        .clone()
        .unwrap_or_else(|| PathBuf::from(format!(".factory-data/runner-{}.sqlite3", args.id)));
    let parent = journal.parent().unwrap_or(Path::new(".")).canonicalize()?;
    let root = crate::paths::group(&parent, "archive-blobs");
    let directory = root.join(crate::paths::name(&parent, command)?);
    if !directory.try_exists()? {
        return Ok(());
    }
    require_identity(
        fs::symlink_metadata(&root)?.is_dir()
            && root.canonicalize()? == root
            && fs::symlink_metadata(&directory)?.is_dir()
            && directory.canonicalize()? == directory,
        "Archivcache wurde umgeleitet; keine fremden Dateien löschen",
    )?;
    let mut files = Vec::new();
    for entry in fs::read_dir(&directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_str().context("Unbekannter Name im Archivcache")?;
        require_identity(
            entry.file_type()?.is_file()
                && (name.starts_with(".tmp")
                    || (name.len() == 64 && name.bytes().all(|c| c.is_ascii_hexdigit()))),
            "Archivcache enthält fremde Einträge; keine fremden Dateien löschen",
        )?;
        files.push(entry.path());
    }
    for file in files {
        fs::remove_file(file)?;
    }
    fs::remove_dir(directory)?;
    Ok(())
}

#[cfg(test)]
#[path = "../tests/unit/input_purges/tests.rs"]
mod tests;
