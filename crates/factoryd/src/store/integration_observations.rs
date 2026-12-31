//! Integration timelines extend the existing desktop observation worker.
//! Durable state is only a revision marker; requests never compute or enqueue.
use super::*;
use factory_protocol::desktop_reads::IntentIntegration;
use std::collections::{BTreeMap, BTreeSet};

// Amortize the shared desktop snapshot across historical timelines. Use the
// outbox deadline for backfill only: real edits remain immediately eligible.
const BATCH: usize = 16;
const BACKFILL_INTERVAL_MS: u64 = 1000;
type RevisionKey = (ProjectId, u64, u64, bool);

#[derive(Default)]
pub(super) struct Backfill {
    pending: BTreeSet<RevisionKey>,
    // A cold timeline is not a desktop change unless a reader saw it pending.
    // This tracks notification recipients only, never work or its priority.
    observed_missing: BTreeSet<(ProjectId, u64)>,
    due: u64,
}

impl Backfill {
    fn published(&mut self, project: ProjectId, id: u64, replaced: bool) -> bool {
        self.observed_missing.remove(&(project, id)) || replaced
    }

    // A real desktop event can preempt an outbox deadline. Only new/changed
    // revisions bypass that deadline, never the entire historical backlog.
    fn select(
        &mut self,
        changed: &BTreeSet<ProjectId>,
        mut work: Vec<RevisionKey>,
        now: u64,
    ) -> (Vec<RevisionKey>, BTreeSet<ProjectId>, u64) {
        work.sort_by_key(|row| self.pending.contains(row));
        let fresh = work
            .iter()
            .take_while(|row| !self.pending.contains(row))
            .count();
        let count = if now >= self.due {
            BATCH.min(work.len())
        } else {
            fresh.min(BATCH)
        };
        let rest = work.split_off(count);
        self.pending.retain(|row| !changed.contains(&row.0));
        self.pending.extend(rest.iter().copied());
        if now >= self.due && !rest.is_empty() {
            self.due = now.saturating_add(BACKFILL_INTERVAL_MS);
        }
        (work, rest.iter().map(|row| row.0).collect(), self.due)
    }
}
pub(super) struct Sample {
    project: ProjectId,
    revision: u64,
    value: IntentIntegration,
}

fn pending<'a>(
    rows: impl Iterator<Item = &'a (ProjectId, u64, u64, bool)>,
    cached: &BTreeMap<u64, Arc<Sample>>,
) -> Vec<(ProjectId, u64, u64, bool)> {
    rows.filter(|(project, id, revision, _)| {
        cached
            .get(id)
            .is_none_or(|value| value.project != *project || value.revision != *revision)
    })
    .copied()
    .collect()
}

impl Store {
    pub(super) fn refresh_integration_observations(
        &self,
        db: &Transaction<'_>,
        changed: &BTreeSet<ProjectId>,
    ) -> Result<(BTreeSet<ProjectId>, u64)> {
        let rows=db.prepare("SELECT DISTINCT i.project_id,i.sequence,r.revision,p.paused
            FROM tickets t JOIN active_projects p ON p.id=t.project_id
            JOIN commands c ON c.id=t.execution_command
            LEFT JOIN command_agents a ON a.command_id=c.id
            LEFT JOIN command_agents parent ON parent.command_id=a.merge_parent
            JOIN project_integrations i ON i.project_id=t.project_id
                AND i.command_id=COALESCE(a.merge_source,parent.merge_source,a.approved_publication_source,c.id)
            JOIN integration_read_revisions r ON r.integration=i.sequence
            WHERE t.project_id=ANY($1::text[]) AND NOT EXISTS(SELECT 1 FROM deleted_intents d WHERE d.ticket_id=t.id)
            ORDER BY i.sequence DESC")?
            .query_map([changed.iter().map(ToString::to_string).collect::<Vec<_>>()],|row|Ok((
                row.get::<_,String>(0)?.parse().map_err(|_|pg::Error::Conversion)?,
                row.get(1)?,row.get(2)?,row.get(3)?
            )))?.collect::<pg::Result<Vec<_>>>()?;
        let (work, remaining, deadline) = {
            let mut cache = self.4.lock().map_err(|_| StoreError::Internal)?;
            let ids = rows.iter().map(|row| row.1).collect::<BTreeSet<_>>();
            cache
                .integrations
                .retain(|id, sample| !changed.contains(&sample.project) || ids.contains(id));
            cache
                .integration_backfill
                .observed_missing
                .retain(|(project, id)| !changed.contains(project) || ids.contains(id));
            let work = pending(rows.iter(), &cache.integrations);
            cache
                .integration_backfill
                .select(changed, work, crate::unix_ms())
        };
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        for (project, id, revision, paused) in work {
            groups
                .entry((project, paused))
                .or_default()
                .push((id, revision));
        }
        let mut built = Vec::new();
        for ((project, paused), items) in groups {
            let ids = items
                .iter()
                .map(|(id, _)| id.to_string())
                .collect::<Vec<_>>();
            let mut values = desktop_reads::integration_detail(db, project, &ids, paused)?;
            for (id, revision) in items {
                let value = values.remove(&id).ok_or(StoreError::Internal)?;
                built.push((
                    id,
                    Arc::new(Sample {
                        project,
                        revision,
                        value,
                    }),
                ));
            }
        }
        if !built.is_empty() {
            let mut cache = self.4.lock().map_err(|_| StoreError::Internal)?;
            let mut notify = false;
            for (id, sample) in built {
                let project = sample.project;
                let replaced = cache.integrations.insert(id, sample).is_some();
                notify |= cache.integration_backfill.published(project, id, replaced);
            }
            if notify {
                cache.desktop_generation = cache
                    .desktop_generation
                    .checked_add(1)
                    .ok_or(StoreError::Internal)?;
            }
        }
        Ok((remaining, deadline))
    }

    pub(super) fn observed_intent_integration(
        &self,
        db: &Transaction<'_>,
        project: ProjectId,
        id: u64,
        paused: bool,
        revision: u64,
    ) -> Result<(Option<IntentIntegration>, bool)> {
        let sample = {
            let mut cache = self.4.lock().map_err(|_| StoreError::Internal)?;
            observed_sample(&mut cache, project, id)
        };
        // Progress is a small indexed selection, including time-sensitive leases
        // and shared project availability. Never cache these as timeline facts.
        let progress =
            project_integrations::integration_progress(db, project, paused, None, Some(id))?
                .ok_or(StoreError::Internal)?;
        let pending = sample
            .as_ref()
            .is_none_or(|sample| sample.revision != revision);
        let mut value = sample
            .map(|sample| sample.value.clone())
            .unwrap_or_else(|| IntentIntegration {
                progress: progress.clone(),
                steps: vec![],
                timeline: None,
            });
        value.progress = progress.clone();
        if let Some(timeline) = &mut value.timeline {
            for task in timeline
                .tasks
                .iter_mut()
                .filter(|task| task.integration == id)
            {
                task.progress = progress.clone();
            }
        }
        Ok((Some(value), pending))
    }

    pub(super) fn continue_integration_observations(
        &self,
        (projects, deadline): (BTreeSet<ProjectId>, u64),
    ) -> Result<()> {
        if projects.is_empty() {
            return Ok(());
        }
        // Reuse the native outbox revision fence: the current worker cannot
        // acknowledge these newer revisions when finishing its previous batch.
        let mut db = self.0.background("desktop")?;
        let tx = db.transaction()?;
        tx.prepare(
            "SELECT factory_background_enqueue('desktop',id,$2) FROM unnest($1::text[]) AS p(id)",
        )?
        .query_map(
            params![
                projects.iter().map(ToString::to_string).collect::<Vec<_>>(),
                deadline
            ],
            |_| Ok(()),
        )?
        .collect::<pg::Result<Vec<_>>>()?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/integration_observations.rs"]
mod tests;

fn observed_sample(
    cache: &mut super::read_observations::Observations,
    project: ProjectId,
    id: u64,
) -> Option<Arc<Sample>> {
    let sample = cache
        .integrations
        .get(&id)
        .filter(|sample| sample.project == project)
        .cloned();
    if sample.is_none() {
        cache
            .integration_backfill
            .observed_missing
            .insert((project, id));
    }
    sample
}
