//! Decode decision facts only on changed current turns, never in view requests.
use super::super::*;

impl Store {
    pub fn refresh_direct_decisions(&self) -> Result<usize> {
        let Some(mut db)=self.0.try_projection() else {return Err(StoreError::WorkConflict);};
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
        let pending=super::evaluate_decisions(&tx,&current)?;
        tx.commit()?;
        // The expensive source query has ended. A busy workflow writer yields
        // without acknowledging work; a changed source revision rejects the plan.
        let Some(mut writer)=self.0.try_write().map_err(|_|StoreError::Internal)? else {return Err(StoreError::WorkConflict);};
        let tx=writer.transaction()?;
        let mut applied=0;
        for (id,revision) in work {
            if tx.execute("DELETE FROM direct_decision_work WHERE command_id=$1 AND revision=$2",
                params![id,revision])?!=1 {continue;}
            let old:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM direct_decision_cache WHERE command_id=$1)",
                [&id],|row|row.get(0))?;
            let next=pending.contains(&id);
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
