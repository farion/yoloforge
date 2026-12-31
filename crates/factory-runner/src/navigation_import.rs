//! Native navigation is imported independently of agent turns and GUI reads.
use crate::{journal::Journal, Args};
use anyhow::{Context, Result};
use factory_core::*;
use factory_protocol::{client::FactoryClient, subagents::*};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Family {
    command: Option<CommandId>,
    attempted: Option<CommandId>,
    cache_loaded: bool,
    native: BTreeMap<String, serde_json::Value>,
    shells: Vec<NativeShell>,
    sessions: Vec<Subagent>,
    next: Option<Instant>,
    purging: bool,
    waiting_for_answer: bool,
    inventory: Option<CommandId>,
    unavailable: Option<CommandId>,
}
impl Family {
    fn restore_completed(&mut self, presence: &NavigationPresence) {
        self.shells
            .retain(|shell| !presence.completed_shells.contains_key(&shell.id));
        self.shells.extend(presence.completed_shells.iter().map(
            |(id, (start, status, end, cursor))| NativeShell {
                id: id.clone(),
                started_unix_ms: *start,
                status: status.clone(),
                ended_unix_ms: *end,
                output_cursor: *cursor,
                output_start: *cursor,
                output_size: *cursor,
                ..Default::default()
            },
        ));
    }

    fn changed_shells(&self, observed: &[NativeShell]) -> Vec<NativeShell> {
        let known = self
            .shells
            .iter()
            .map(|s| (&s.id, s))
            .collect::<BTreeMap<_, _>>();
        observed
            .iter()
            .filter(|s| {
                known.get(&s.id).is_none_or(|old| {
                    old.started_unix_ms != s.started_unix_ms
                        || old.ended_unix_ms != s.ended_unix_ms
                        || old.status != s.status
                        || old.output_cursor != s.output_cursor
                        || old.output_size != s.output_size
                        || !s.output.is_empty()
                })
            })
            .cloned()
            .collect()
    }

    fn needs_refresh(
        &self,
        id: CommandId,
        session: &str,
        dirty: &BTreeSet<String>,
        now: Instant,
    ) -> bool {
        if self.purging || self.unavailable == Some(id) {
            return false;
        }
        self.attempted != Some(id)
            || dirty.contains(session)
            || dirty.iter().any(|id| self.native.contains_key(id))
            || self.next.is_some_and(|due| due <= now)
    }

    fn failed(&mut self, error: &anyhow::Error) {
        if error
            .downcast_ref::<factory_protocol::client::ClientError>()
            .is_some_and(|e| e.session_purging())
        {
            // Deletion is an irreversible import fence, not a transient failure.
            self.purging = true;
            self.next = None;
        } else if error
            .downcast_ref::<factory_opencode::RequestFailure>()
            .is_some_and(|e| e.status.as_u16() == 404 && e.operation.starts_with("/api/session/"))
        {
            // Retain the last inventory. A native event or continuation can wake
            // a missing session; a clock cannot bring deleted history back.
            self.next = None;
        }
    }
}
fn follow_deadline(shells: &[NativeShell], waiting: bool, now: Instant) -> Option<Instant> {
    if shells.iter().any(|s| s.output_cursor < s.output_size) {
        return Some(now);
    }
    (waiting || shells.iter().any(|s| s.status == "running")).then(|| now + Duration::from_secs(2))
}

const FAMILIES_PER_STEP: usize = 4;

#[derive(Default)]
pub(crate) struct State {
    families: BTreeMap<CommandId, Family>,
    last: Option<CommandId>,
}
impl State {
    pub(crate) fn factory_changed(&mut self, now: Instant, scope: Option<&[CommandId]>) {
        for (root, family) in &mut self.families {
            if !family.waiting_for_answer || family.purging || family.unavailable.is_some() {
                continue;
            }
            if scope.is_some_and(|ids| {
                !ids.contains(root) && !family.attempted.is_some_and(|id| ids.contains(&id))
            }) {
                continue;
            }
            family.next = Some(now);
        }
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.families.values().filter_map(|f| f.next).min()
    }

    fn select(
        &mut self,
        mut ids: Vec<(CommandId, CommandId)>,
        dirty: &BTreeSet<String>,
        now: Instant,
    ) -> Vec<(CommandId, CommandId)> {
        if let Some(position) = self
            .last
            .and_then(|last| ids.iter().position(|(id, _)| *id == last))
        {
            let len = ids.len();
            ids.rotate_left((position + 1) % len);
        }
        let mut roots = BTreeSet::new();
        let mut selected = Vec::new();
        for (id, root) in ids {
            roots.insert(root);
            let family = self.families.entry(root).or_default();
            if !family.needs_refresh(id, &agent_session_id(root), dirty, now) {
                continue;
            }
            if selected.len() == FAMILIES_PER_STEP {
                family.next = Some(now);
                continue;
            }
            self.last = Some(id);
            selected.push((id, root));
        }
        self.families.retain(|root, _| roots.contains(root));
        selected
    }

    pub(crate) async fn step(
        &mut self,
        factory: &FactoryClient,
        journal: &Journal,
        args: &Args,
        registration: RegistrationId,
        dirty: &BTreeSet<String>,
    ) -> Result<()> {
        let commands = journal.navigation_commands()?;
        let missing = commands
            .iter()
            .copied()
            .filter(|(id, root, _)| {
                self.families
                    .get(root)
                    .is_none_or(|f| !f.purging && f.inventory != Some(*id))
            })
            .collect::<Vec<_>>();
        for chunk in missing.chunks(1024) {
            let request = NavigationInventory {
                commands: chunk.iter().map(|&(id, _, epoch)| (id, epoch)).collect(),
            };
            let flags = match factory
                .navigation_inventory(args.id, registration, &request)
                .await
            {
                Ok(flags) => Some(flags),
                Err(factory_protocol::client::ClientError::Http { status, .. })
                    if status.as_u16() == 404 =>
                {
                    None
                }
                Err(error) => {
                    for &(_, root, _) in chunk {
                        self.families.entry(root).or_default().next =
                            Some(Instant::now() + Duration::from_secs(8));
                    }
                    return Err(error.into());
                }
            };
            for &(id, root, _) in chunk {
                let family = self.families.entry(root).or_default();
                family.inventory = Some(id);
                family.unavailable = None;
                if let Some(flags) = &flags {
                    let Some(presence) = flags.get(&id) else {
                        family.unavailable = Some(id);
                        family.next = None;
                        continue;
                    };
                    family.cache_loaded = !presence.navigation;
                    family.restore_completed(presence);
                    family.waiting_for_answer |= presence.questions;
                } else {
                    family.waiting_for_answer = true;
                }
            }
        }
        let selected = self.select(
            commands
                .into_iter()
                .map(|(id, root, _)| (id, root))
                .collect(),
            dirty,
            Instant::now(),
        );
        for (id, root) in selected {
            let family = self
                .families
                .get_mut(&root)
                .expect("Selected navigation family");
            // A failed observation owns a retry deadline; it never clears the last good inventory.
            family.next = Some(Instant::now() + Duration::from_secs(8));
            family.attempted = Some(id);
            let attempt = async {
                let record = journal
                    .record(id)?
                    .context("Native navigation command disappeared")?;
                if !family.cache_loaded {
                    let cached = factory
                        .navigation_cache(&record.command, registration)
                        .await?;
                    family
                        .shells
                        .retain(|s| s.status != "running" && s.output_cursor == s.output_size);
                    family.shells.extend(cached.shells);
                    family.sessions = cached.entries;
                    family.cache_loaded = true;
                }
                let effective = crate::setup::effective(args, &record.command)?;
                let api = factory_opencode::OpenCodeClient::from_registration(
                    effective
                        .opencode_registration
                        .as_ref()
                        .context("Native navigation registration missing")?,
                )?;
                let mut observed = api
                    .navigation(&record.command.session_id(), &family.shells)
                    .await?;
                let present = observed
                    .sessions
                    .iter()
                    .map(|s| s.session_id.clone())
                    .collect::<BTreeSet<_>>();
                for old in &family.sessions {
                    if present.contains(&old.session_id) {
                        continue;
                    }
                    let mut retained = old.clone();
                    if old.status.is_none()
                        || matches!(
                            old.status.as_deref(),
                            Some("working" | "needs_input" | "idle")
                        )
                    {
                        if api.session(&old.session_id).await?.is_none() {
                            retained.status = Some("removed".into());
                            retained.ended_unix_ms = None;
                        } else if old.status.is_none() {
                            anyhow::bail!("Native session is missing from its parent inventory");
                        }
                    }
                    observed.sessions.push(retained);
                }
                // Cached rosters are sorted by ID, not ancestry. Keep the report's
                // tree validation authoritative after a restart or native deletion.
                let mut children = BTreeMap::<String, Vec<Subagent>>::new();
                for child in observed.sessions {
                    children
                        .entry(child.parent_session_id.clone())
                        .or_default()
                        .push(child);
                }
                let mut parents = std::collections::VecDeque::from([record.command.session_id()]);
                let mut ordered = Vec::new();
                while let Some(parent) = parents.pop_front() {
                    for child in children.remove(&parent).unwrap_or_default() {
                        parents.push_back(child.session_id.clone());
                        ordered.push(child);
                    }
                }
                anyhow::ensure!(
                    children.is_empty(),
                    "Native navigation roster has a missing parent"
                );
                observed.sessions = ordered;
                let now = crate::startup::unix_ms();
                let shells = family.changed_shells(&observed.shells);
                let sessions_changed =
                    family.command != Some(id) || family.sessions != observed.sessions;
                if (!observed.sessions.is_empty() && sessions_changed) || !shells.is_empty() {
                    factory
                        .report_navigation(
                            &record.command,
                            registration,
                            &NavigationReport {
                                ownership_epoch: record.command.ownership_epoch,
                                observed_unix_ms: now,
                                sessions: if sessions_changed {
                                    observed.sessions.clone()
                                } else {
                                    vec![]
                                },
                                shells,
                            },
                        )
                        .await?;
                }
                let waiting = !observed.questions.is_empty();
                let mut retry_delivery = false;
                if !waiting && !family.waiting_for_answer {
                    // Both inventories are empty; there is no snapshot to reconcile.
                } else if observed.native.is_empty() {
                    factory
                        .sync_questions(
                            record.command.runner_id,
                            registration,
                            id,
                            &factory_protocol::QuestionSnapshot {
                                ownership_epoch: record.command.ownership_epoch,
                                family: true,
                                questions: vec![],
                            },
                        )
                        .await?;
                } else if record.agent.is_some() {
                    if let Some(_claim) = journal.claim_record(id)? {
                        // History reads never lease the execution record. Only the
                        // existing reply-delivery transaction needs its current state.
                        let mut latest = journal
                            .record(id)?
                            .context("Native question command disappeared")?;
                        latest.question_snapshot = Some(observed.questions);
                        retry_delivery = crate::questions::process_family(
                            factory,
                            journal,
                            &mut latest,
                            &effective,
                            registration,
                        )
                        .await?;
                        journal.save(&latest)?;
                    } else {
                        retry_delivery = true;
                    }
                }
                for child in &observed.sessions {
                    let Some(info) = observed.native.get(&child.session_id) else {
                        continue;
                    };
                    let old = family.native.get(&child.session_id);
                    let full = old.is_none()
                        || child.status.as_deref() != Some("working")
                            && old.is_some_and(|old| old["time"]["idle"] != info["time"]["idle"]);
                    if !full && old == Some(info) && !dirty.contains(&child.session_id) {
                        continue;
                    }
                    let mut cursor = None;
                    loop {
                        let (messages, next) = if full {
                            api.archive_page(&child.session_id, cursor.as_deref())
                                .await?
                        } else {
                            (api.live_archive_page(&child.session_id).await?, None)
                        };
                        factory
                            .report_subagent(
                                record.command.runner_id,
                                registration,
                                id,
                                &ReportSubagent {
                                    ownership_epoch: record.command.ownership_epoch,
                                    child: child.clone(),
                                    messages,
                                },
                            )
                            .await?;
                        if next.is_none() {
                            break;
                        }
                        cursor = next;
                    }
                }
                family.command = Some(id);
                family.native = observed.native;
                family.shells = observed.shells;
                for shell in &mut family.shells {
                    shell.output.clear();
                    shell.output_start = shell.output_cursor;
                }
                family.sessions = observed.sessions.clone();
                family.waiting_for_answer = waiting || retry_delivery;
                family.next = follow_deadline(&family.shells, retry_delivery, Instant::now());
                Ok::<_, anyhow::Error>(())
            }
            .await;
            if let Err(error) = attempt {
                family.failed(&error);
                let action = if family.purging {
                    "stopped for session deletion"
                } else if family.next.is_none() {
                    "waiting for a native session change"
                } else {
                    "deferred"
                };
                eprintln!("Native navigation for {root} {action}: {error:#}");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/unit/navigation_import.rs"]
mod tests;
