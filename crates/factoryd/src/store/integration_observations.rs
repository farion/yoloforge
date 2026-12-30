//! Integration timelines extend the existing desktop observation worker.
//! Durable state is only a revision marker; requests never compute or enqueue.
use super::*;
use factory_protocol::desktop_reads::IntentIntegration;
use std::collections::{BTreeMap,BTreeSet};

// Amortize the shared desktop snapshot across historical timelines. Use the
// outbox deadline for backfill only: real edits remain immediately eligible.
const BATCH:usize=24;
const BACKFILL_INTERVAL_MS:u64=500;
pub(super) struct Sample {
    project:ProjectId,
    revision:u64,
    value:IntentIntegration,
}

fn pending<'a>(rows:impl Iterator<Item=&'a (ProjectId,u64,u64,bool)>,
    cached:&BTreeMap<u64,Arc<Sample>>)->Vec<(ProjectId,u64,u64,bool)> {
    rows.filter(|(project,id,revision,_)|cached.get(id)
        .is_none_or(|value|value.project!=*project || value.revision!=*revision))
        .copied().collect()
}

impl Store {
    pub(super) fn refresh_integration_observations(&self,db:&Transaction<'_>,changed:&BTreeSet<ProjectId>)
        ->Result<BTreeSet<ProjectId>> {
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
        let work={
            let mut cache=self.4.lock().map_err(|_|StoreError::Internal)?;
            let ids=rows.iter().map(|row|row.1).collect::<BTreeSet<_>>();
            cache.integrations.retain(|id,sample|!changed.contains(&sample.project) || ids.contains(id));
            pending(rows.iter(),&cache.integrations)
        };
        let mut built=Vec::new();
        for (project,id,revision,paused) in work.iter().take(BATCH) {
            let value=Self::integration_projection(db,*project,*id,*paused)?;
            built.push((*id,Arc::new(Sample {project:*project,revision:*revision,value})));
        }
        let remaining=work.iter().skip(BATCH).map(|row|row.0).collect();
        if !built.is_empty() {
            let mut cache=self.4.lock().map_err(|_|StoreError::Internal)?;
            cache.integrations.extend(built);
            cache.desktop_generation=cache.desktop_generation.checked_add(1).ok_or(StoreError::Internal)?;
        }
        Ok(remaining)
    }

    pub(super) fn observed_intent_integration(&self,db:&Transaction<'_>,project:ProjectId,id:u64,paused:bool,revision:u64)
        ->Result<(Option<IntentIntegration>,bool)> {
        let sample=self.4.lock().map_err(|_|StoreError::Internal)?.integrations.get(&id)
            .filter(|sample|sample.project==project).cloned();
        // Progress is a small indexed selection, including time-sensitive leases
        // and shared project availability. Never cache these as timeline facts.
        let progress=project_integrations::integration_progress(db,project,paused,None,Some(id))?
            .ok_or(StoreError::Internal)?;
        let pending=sample.as_ref().is_none_or(|sample|sample.revision!=revision);
        let mut value=sample.map(|sample|sample.value.clone()).unwrap_or_else(||
            IntentIntegration {progress:progress.clone(),steps:vec![],timeline:None});
        value.progress=progress.clone();
        if let Some(timeline)=&mut value.timeline {
            for task in timeline.tasks.iter_mut().filter(|task|task.integration==id) {
                task.progress=progress.clone();
            }
        }
        Ok((Some(value),pending))
    }

    pub(super) fn continue_integration_observations(&self,projects:BTreeSet<ProjectId>)->Result<()> {
        if projects.is_empty() {return Ok(());}
        // Reuse the native outbox revision fence: the current worker cannot
        // acknowledge these newer revisions when finishing its previous batch.
        let mut db=self.0.background("desktop")?;
        let tx=db.transaction()?;
        let deadline=crate::unix_ms()+BACKFILL_INTERVAL_MS;
        tx.prepare("SELECT factory_background_enqueue('desktop',id,$2) FROM unnest($1::text[]) AS p(id)")?
            .query_map(params![projects.iter().map(ToString::to_string).collect::<Vec<_>>(),deadline],|_|Ok(()))?
            .collect::<pg::Result<Vec<_>>>()?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/integration_observations.rs"]
mod tests;
