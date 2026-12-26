//! Native navigation is imported independently of agent turns and GUI reads.
use crate::{Args,journal::Journal};
use anyhow::{Context,Result};
use factory_core::*;
use factory_protocol::{client::FactoryClient,subagents::*};
use std::{collections::{BTreeMap,BTreeSet},time::{Duration,Instant}};

#[derive(Default)]
struct Family {
    command:Option<CommandId>,
    attempted:Option<CommandId>,
    cache_loaded:bool,
    native:BTreeMap<String,serde_json::Value>,
    shells:Vec<NativeShell>,
    sessions:Vec<Subagent>,
    next:Option<Instant>,
}
impl Family {
    fn needs_refresh(&self,id:CommandId,session:&str,dirty:&BTreeSet<String>,now:Instant)->bool {
        self.attempted!=Some(id) || dirty.contains(session) || dirty.iter().any(|id|self.native.contains_key(id))
            || self.next.is_some_and(|due|due<=now)
    }
}
fn follow_deadline(shells:&[NativeShell],waiting:bool,now:Instant)->Option<Instant> {
    if shells.iter().any(|s|s.output_cursor<s.output_size){return Some(now);}
    (waiting || shells.iter().any(|s|s.status=="running")).then(||now+Duration::from_secs(2))
}

#[derive(Default)]
pub(crate) struct State {families:BTreeMap<CommandId,Family>}
impl State {
    pub(crate) fn deadline(&self)->Option<Instant> {self.families.values().filter_map(|f|f.next).min()}

    pub(crate) async fn step(&mut self,factory:&FactoryClient,journal:&Journal,args:&Args,
        registration:RegistrationId,dirty:&BTreeSet<String>)->Result<()> {
        let ids=journal.navigation_commands()?;
        let mut roots=BTreeSet::new();
        for id in ids {
            let Some(record)=journal.record(id)? else {continue;};
            let root=record.command.session_root();
            roots.insert(root);
            let family=self.families.entry(root).or_default();
            if !family.needs_refresh(id,&record.command.session_id(),dirty,Instant::now()) {continue;}
            // A failed observation owns a retry deadline; it never clears the last good inventory.
            family.next=Some(Instant::now()+Duration::from_secs(8));
            family.attempted=Some(id);
            let attempt=async {
            let record=journal.record(id)?.context("Native navigation command disappeared")?;
            if !family.cache_loaded {
                let cached=factory.navigation_cache(&record.command,registration).await?;
                family.shells=cached.shells;
                family.sessions=cached.entries;
                family.cache_loaded=true;
            }
            let effective=crate::setup::effective(args,&record.command)?;
            let api=factory_opencode::OpenCodeClient::from_registration(
                effective.opencode_registration.as_ref().context("Native navigation registration missing")?)?;
            let mut observed=api.navigation(&record.command.session_id(),&family.shells).await?;
            let present=observed.sessions.iter().map(|s|s.session_id.clone()).collect::<BTreeSet<_>>();
            for old in &family.sessions {
                if present.contains(&old.session_id){continue;}
                let mut retained=old.clone();
                if old.status.is_none() || matches!(old.status.as_deref(),Some("working"|"needs_input"|"idle")) {
                    if api.session(&old.session_id).await?.is_none() {
                        retained.status=Some("removed".into());
                        retained.ended_unix_ms=None;
                    } else if old.status.is_none() {
                        anyhow::bail!("Native session is missing from its parent inventory");
                    }
                }
                observed.sessions.push(retained);
            }
            // Cached rosters are sorted by ID, not ancestry. Keep the report's
            // tree validation authoritative after a restart or native deletion.
            let mut children=BTreeMap::<String,Vec<Subagent>>::new();
            for child in observed.sessions {children.entry(child.parent_session_id.clone()).or_default().push(child);}
            let mut parents=std::collections::VecDeque::from([record.command.session_id()]);
            let mut ordered=Vec::new();
            while let Some(parent)=parents.pop_front() {
                for child in children.remove(&parent).unwrap_or_default() {
                    parents.push_back(child.session_id.clone());ordered.push(child);
                }
            }
            anyhow::ensure!(children.is_empty(),"Native navigation roster has a missing parent");
            observed.sessions=ordered;
            let now=crate::startup::unix_ms();
            if family.command!=Some(id) || family.sessions!=observed.sessions || family.shells!=observed.shells {
                factory.report_navigation(&record.command,registration,&NavigationReport {
                    ownership_epoch:record.command.ownership_epoch,observed_unix_ms:now,
                    sessions:if family.command!=Some(id) || family.sessions!=observed.sessions {observed.sessions.clone()}else{vec![]},
                    shells:observed.shells.clone(),
                }).await?;
            }
            let waiting=!observed.questions.is_empty();
            if observed.native.is_empty() {
                factory.sync_questions(record.command.runner_id,registration,id,&factory_protocol::QuestionSnapshot {
                    ownership_epoch:record.command.ownership_epoch,family:true,questions:vec![],
                }).await?;
            } else if record.agent.is_some() {
                if let Some(_claim)=journal.claim_record(id)? {
                    // History reads never lease the execution record. Only the
                    // existing reply-delivery transaction needs its current state.
                    let mut latest=journal.record(id)?.context("Native question command disappeared")?;
                    latest.question_snapshot=Some(observed.questions);
                    crate::questions::process_family(factory,journal,&mut latest,&effective,registration).await?;
                    journal.save(&latest)?;
                }
            }
            for child in &observed.sessions {
                let Some(info)=observed.native.get(&child.session_id) else {continue;};
                let old=family.native.get(&child.session_id);
                let full=old.is_none() || child.status.as_deref()!=Some("working")
                    && old.is_some_and(|old|old["time"]["idle"]!=info["time"]["idle"]);
                if !full && old==Some(info) && !dirty.contains(&child.session_id) {continue;}
                let mut cursor=None;
                loop {
                    let (messages,next)=if full {api.archive_page(&child.session_id,cursor.as_deref()).await?}
                        else {(api.live_archive_page(&child.session_id).await?,None)};
                    factory.report_subagent(record.command.runner_id,registration,id,&ReportSubagent {
                        ownership_epoch:record.command.ownership_epoch,child:child.clone(),messages,
                    }).await?;
                    if next.is_none(){break;}
                    cursor=next;
                }
            }
            family.command=Some(id);
            family.native=observed.native;
            family.shells=observed.shells;
            for shell in &mut family.shells {shell.output.clear();shell.output_start=shell.output_cursor;}
            family.sessions=observed.sessions.clone();
            family.next=follow_deadline(&family.shells,waiting,Instant::now());
            Ok::<_,anyhow::Error>(())
            }.await;
            if let Err(error)=attempt {eprintln!("Native navigation for {root} deferred: {error:#}");}
        }
        self.families.retain(|root,_|roots.contains(root));
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/unit/navigation_import.rs"]
mod tests;
