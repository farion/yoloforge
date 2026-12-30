//! Decode decision facts only on changed current turns, never in view requests.
use super::super::*;

fn can_defer_release(direct: &factory_protocol::directs::Direct, command: CommandId,
    state: CommandState, busy: bool) -> bool {
    !direct.release_agent && direct.state == factory_protocol::directs::DirectState::Open
        && direct.current_command_id == Some(command) && state == CommandState::Succeeded && !busy
}

fn release_offered(rows: Vec<(Option<Vec<u8>>, Option<String>)>) -> bool {
    rows.into_iter().any(|(summary,text)| {
        summary.and_then(|bytes|String::from_utf8(bytes).ok()).into_iter().chain(text)
            .any(|text|matches!(factory_protocol::directs::suggestion(&text),
                Some((factory_protocol::directs::SuggestedAction::Release,_))))
    })
}

impl Store {
    pub fn defer_direct_release(&self, id: CommandId, body: factory_protocol::directs::DeferDirectRelease) -> Result<factory_protocol::directs::Direct> {
        self.mutate(body.request_id, "direct.defer_release", &body, |tx| {
            let mut direct = super::load(tx, id)?;
            let command = super::super::command_storage::load(tx, body.command_id)?;
            if !can_defer_release(&direct, command.id, command.state, super::busy(tx, &direct)?) {
                return Err(StoreError::WorkConflict);
            }
            if direct.release_deferred() { return Ok(direct); }
            // Explicit writes also validate plain rollout offers; background
            // navigation projection keeps its cheap link-prefiltered reads.
            let rows = tx.prepare(super::DECISION_FACTS_SQL)?
                .query_map(params![vec![command.id.to_string()],true], |row| Ok((
                    row.get::<_,Option<Vec<u8>>>(1)?, row.get::<_,Option<String>>(3)?)))?
                .collect::<pg::Result<Vec<_>>>()?;
            if !release_offered(rows) { return Err(StoreError::Invalid("This turn has no release suggestion")); }
            direct.deferred_release_command_id = Some(command.id);
            direct.decision_pending = false;
            super::save(tx, &direct)?;
            event(tx, "direct.state", id.to_string(), &direct)?;
            Ok(direct)
        })
    }

    pub fn refresh_direct_decisions(&self) -> Result<usize> {
        let mut db=self.0.background("decisions")?;
        {
            let tx=db.projection_transaction()?;
            let ready:bool=tx.query_row("SELECT ready FROM direct_decision_bootstrap",[],|row|row.get(0))?;
            if !ready {
                tx.execute("INSERT INTO direct_decision_work(command_id)
                    SELECT DISTINCT current_command_id FROM directs
                    WHERE current_command_id IS NOT NULL AND NOT deleted AND state<>'archived'
                    ON CONFLICT(command_id) DO UPDATE SET revision=excluded.revision",[])?;
                tx.execute("UPDATE direct_decision_bootstrap SET ready=true",[])?;
            }
            tx.commit()?;
        }
        let tx=db.read_transaction()?;
        let work=tx.prepare("SELECT command_id,revision FROM direct_decision_work ORDER BY revision LIMIT 16")?
            .query_map([],|row|Ok((row.get::<_,String>(0)?,row.get::<_,u64>(1)?)))?
            .collect::<pg::Result<Vec<_>>>()?;
        if work.is_empty() {return Ok(0);}
        let ids=work.iter().map(|(id,_)|id.clone()).collect::<Vec<_>>();
        let current=tx.prepare("SELECT DISTINCT current_command_id FROM directs
            WHERE current_command_id=ANY($1::text[]) AND NOT deleted AND state<>'archived'")?
            .query_map([ids],|row|row.get::<_,String>(0))?.collect::<pg::Result<Vec<_>>>()?;
        let decisions=super::evaluate_decisions(&tx,&current)?;
        tx.commit()?;
        drop(db);
        // The source snapshot and its connection are released before the bounded
        // write waits. A changed source revision still rejects the old plan.
        let mut writer=self.0.background("decisions")?;
        let tx=writer.transaction()?;
        let mut applied=0;
        for (id,revision) in work {
            if tx.execute("DELETE FROM direct_decision_work WHERE command_id=$1 AND revision=$2",
                params![id,revision])?!=1 {continue;}
            let old:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM direct_decision_cache WHERE command_id=$1)",
                [&id],|row|row.get(0))?;
            // Only explicit, decision-free completions enter the read model.
            // Missing archives/signals can never briefly publish a green tick.
            let next=decisions.get(&id)==Some(&false);
            if next {
                tx.execute("INSERT INTO direct_decision_cache(command_id) VALUES($1) ON CONFLICT DO NOTHING",[&id])?;
            } else {
                tx.execute("DELETE FROM direct_decision_cache WHERE command_id=$1",[&id])?;
            }
            if old!=next {event(&tx,"direct.attention",id.clone(),&Revision(revision))?;}
            applied+=1;
        }
        tx.commit()?;
        Ok(applied)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/store/direct_decisions/tests.rs"]
mod tests;
