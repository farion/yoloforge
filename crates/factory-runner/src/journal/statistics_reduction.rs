//! Expensive local reduction never owns the command journal's writer.
use super::*;
use std::collections::{btree_map::Entry, BTreeMap, BTreeSet};

struct LedgerWork {
    ledger: LocalFileLedger,
    expected: Option<u64>,
    old_hashes: Vec<String>,
    changed: bool,
}
struct PreparedFile {
    path: String,
    expected: Option<u64>,
    initial: Option<(String, bool, String)>,
    latest: (String, bool, String),
    revision: u64,
}
struct PreparedStatistics {
    scope: String,
    events: Vec<MeasuredEvent>,
    summaries: Vec<FileSummary>,
    files: Vec<PreparedFile>,
    states: BTreeMap<String, (bool, Vec<u8>)>,
    obsolete: BTreeSet<String>,
}

pub(super) fn measure(
    journal: &Journal,
    command: &RunnerCommand,
    events: &[NativeStatisticEvent],
) -> Result<(Vec<MeasuredEvent>, Vec<FileSummary>)> {
    let batch = prepare(journal, command, events)?;
    apply(journal, &batch)?;
    Ok((batch.events, batch.summaries))
}

fn prepare(
    journal: &Journal,
    command: &RunnerCommand,
    events: &[NativeStatisticEvent],
) -> Result<PreparedStatistics> {
    let scope = command
        .intent_key
        .as_ref()
        .filter(|key| !key.is_empty())
        .map(|key| {
            format!(
                "intent/{}/{key}",
                command.workspace_spec.as_ref().map_or_else(
                    || command.stream_id.to_string(),
                    |spec| spec.project_id.to_string()
                )
            )
        })
        .unwrap_or_else(|| format!("session/{}", command.session_root()));
    let mut measured = Vec::new();
    let mut ledgers = BTreeMap::new();
    for event in events {
        if event.files.is_empty() {
            measured.push(MeasuredEvent::from_native(event, 0, vec![]));
        }
        for (part, file) in event.files.iter().enumerate() {
            let (before, after) = file.states.clone().unwrap_or_else(|| {
                (
                    FileState::from_bytes(&file.before),
                    FileState::from_bytes(&file.after),
                )
            });
            let (added, removed) = if file.complete {
                before.delta(&after)
            } else {
                (0, 0)
            };
            let measurement = FileMeasurement {
                path: file.path.clone(),
                before_hash: before.identity(file.before_exists),
                after_hash: after.identity(file.after_exists),
                binary: before.binary || after.binary,
                before_exists: file.before_exists,
                after_exists: file.after_exists,
                complete: file.complete,
                added,
                removed,
            };
            measured.push(MeasuredEvent::from_native(
                event,
                part as u32,
                vec![measurement],
            ));
            if !file.complete {
                continue;
            }
            let order = format!(
                "{}/{}/{:020}/{:010}",
                unsigned(if event.file_order > 0 {
                    event.file_order
                } else {
                    event.at_ms.saturating_mul(1000)
                }),
                command.session_id(),
                event.sequence,
                part
            );
            let work = match ledgers.entry(file.path.clone()) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    let saved = read_ledger(&journal.db, &scope, &file.path)?;
                    let expected = saved.as_ref().map(|saved| saved.revision);
                    let old_hashes = saved
                        .as_ref()
                        .map(|saved| {
                            saved
                                .initial
                                .iter()
                                .map(|initial| initial.2.hash.clone())
                                .chain(std::iter::once(saved.latest.2.hash.clone()))
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();
                    entry.insert(LedgerWork {
                        expected,
                        old_hashes,
                        changed: false,
                        ledger: saved.unwrap_or_else(|| LocalFileLedger {
                            initial: None,
                            latest: (String::new(), false, FileState::from_bytes(b"")),
                            revision: 0,
                        }),
                    })
                }
            };
            let revision = work.ledger.revision;
            if work.ledger.record(
                order,
                file.before_exists,
                file.after_exists,
                before,
                after,
                event.kind == "intent.final",
            ) {
                anyhow::ensure!(
                    revision < u64::MAX,
                    "Statistics local revision counter exhausted"
                );
                work.changed = true;
            }
        }
    }
    let mut batch = PreparedStatistics {
        scope,
        events: measured,
        summaries: vec![],
        files: vec![],
        states: Default::default(),
        obsolete: Default::default(),
    };
    // Hashing, Myers work, packing and summary calculation all precede the
    // short compare-and-commit transaction shared with command execution.
    for (path, work) in ledgers {
        if let Some(summary) = work.ledger.summary(&path) {
            batch.summaries.push(summary);
        }
        if !work.changed {
            continue;
        }
        let ledger = work.ledger;
        for state in ledger
            .initial
            .iter()
            .map(|initial| &initial.2)
            .chain(std::iter::once(&ledger.latest.2))
        {
            if !batch.states.contains_key(&state.hash) {
                batch
                    .states
                    .insert(state.hash.clone(), (state.binary, packed(state)?));
            }
        }
        batch.obsolete.extend(work.old_hashes);
        batch.files.push(PreparedFile {
            path,
            expected: work.expected,
            revision: ledger.revision,
            initial: ledger
                .initial
                .map(|initial| (initial.0, initial.1, initial.2.hash)),
            latest: (ledger.latest.0, ledger.latest.1, ledger.latest.2.hash),
        });
    }
    Ok(batch)
}

fn apply(journal: &Journal, batch: &PreparedStatistics) -> Result<()> {
    if batch.files.is_empty() {
        return Ok(());
    }
    journal.write(|tx| {
        for file in &batch.files {
            let revision:Option<String>=tx.query_row("SELECT revision FROM statistics_local_files WHERE scope=?1 AND path=?2",
                params![batch.scope,file.path],|row|row.get(0)).optional()?;
            let revision=revision.map(|revision|revision.parse::<u64>()).transpose()?;
            anyhow::ensure!(revision==file.expected,"Statistics endpoints changed during local reduction; retrying on the next background pass");
        }
        for (hash,(binary,bytes)) in &batch.states {
            tx.execute("INSERT INTO statistics_local_states VALUES(?1,?2,?3) ON CONFLICT(hash) DO NOTHING",params![hash,binary,bytes])?;
        }
        for file in &batch.files {
            let initial=file.initial.as_ref();
            tx.execute("INSERT INTO statistics_local_files VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
                ON CONFLICT(scope,path) DO UPDATE SET initial_order=excluded.initial_order,
                initial_exists=excluded.initial_exists,initial_hash=excluded.initial_hash,
                latest_order=excluded.latest_order,latest_exists=excluded.latest_exists,
                latest_hash=excluded.latest_hash,revision=excluded.revision",
                params![batch.scope,file.path,initial.map(|initial|&initial.0),initial.map(|initial|initial.1),
                    initial.map(|initial|&initial.2),file.latest.0,file.latest.1,file.latest.2,unsigned(file.revision)])?;
        }
        for hash in &batch.obsolete {
            tx.execute("DELETE FROM statistics_local_states WHERE hash=?1
                AND NOT EXISTS(SELECT 1 FROM statistics_local_files WHERE initial_hash=?1 OR latest_hash=?1)",[hash])?;
        }
        Ok(())
    })
}

#[cfg(test)]
#[path = "../../tests/unit/journal/statistics_reduction/tests.rs"]
mod tests;
