//! Recompute only dependency-connected native sessions, never the full archive.
use super::*;
use std::sync::Mutex;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Link {
    Root(ProjectId,CommandId),
    Message(ProjectId,String),
    Native(ProjectId,Vec<u8>),
}

#[derive(Default)]
struct Ledger<K: Ord>(BTreeMap<K,BTreeMap<CommandId,u64>>);

impl<K: Ord+Copy> Ledger<K> {
    fn replace(&mut self,group:CommandId,old:&BTreeMap<K,u64>,new:&BTreeMap<K,u64>,
        changes:&mut BTreeMap<K,Option<u64>>) {
        for key in old.keys().chain(new.keys()).copied().collect::<BTreeSet<_>>() {
            let entries=self.0.entry(key).or_default();
            entries.remove(&group);
            if let Some(value)=new.get(&key) {entries.insert(group,*value);}
            // Re-sum only this output bucket. Subtracting saturated u64 totals
            // would lose overflow and corrupt totals after corrections/deletion.
            let total=(!entries.is_empty()).then(||entries.values().map(|v|u128::from(*v))
                .sum::<u128>().min(u128::from(u64::MAX)) as u64);
            if entries.is_empty() {self.0.remove(&key);}
            changes.insert(key,total);
        }
    }
}

#[derive(Default)]
pub(super) struct Changes {
    intents:BTreeMap<TicketId,Option<u64>>,
    sessions:BTreeMap<CommandId,Option<u64>>,
    executions:BTreeMap<CommandId,Option<u64>>,
}
fn publish<K:Ord>(target:&mut BTreeMap<K,u64>,changes:BTreeMap<K,Option<u64>>) {
    for (key,value) in changes {
        match value {Some(value)=>{target.insert(key,value);},None=>{target.remove(&key);}}
    }
}
impl Changes {
    pub(super) fn publish(self,totals:&mut ObservedTokenTotals) {
        publish(&mut totals.by_intent,self.intents);
        publish(&mut totals.by_session,self.sessions);
        publish(&mut totals.by_execution,self.executions);
    }
}

#[derive(Default)]
pub(super) struct Projection {
    samples:BTreeMap<CommandId,Vec<Sample>>,
    links:BTreeMap<Link,BTreeSet<CommandId>>,
    command_links:BTreeMap<CommandId,BTreeSet<Link>>,
    membership:BTreeMap<CommandId,CommandId>,
    groups:BTreeMap<CommandId,(BTreeSet<CommandId>,ObservedTokenTotals)>,
    intents:Ledger<TicketId>,
    sessions:Ledger<CommandId>,
    executions:Ledger<CommandId>,
    #[cfg(test)]
    recomputed:BTreeSet<CommandId>,
}

impl Projection {
    fn remove(&mut self,id:CommandId) {
        self.samples.remove(&id);
        for link in self.command_links.remove(&id).unwrap_or_default() {
            if let Some(ids)=self.links.get_mut(&link) {
                ids.remove(&id);
                if ids.is_empty() {self.links.remove(&link);}
            }
        }
    }
    fn insert(&mut self,id:CommandId,rows:Vec<Sample>) {
        if rows.is_empty() {return;}
        let links=rows.iter().flat_map(|sample| {
            let mut links=vec![Link::Root(sample.project,sample.root),
                Link::Message(sample.project,sample.message.clone())];
            if let Some(native)=sample.native_session.as_ref().filter(|v|!v.is_empty()) {
                links.push(Link::Native(sample.project,native.clone()));
            }
            links
        }).collect::<BTreeSet<_>>();
        for link in &links {self.links.entry(link.clone()).or_default().insert(id);}
        self.command_links.insert(id,links);
        self.samples.insert(id,rows);
    }
    fn connected(&self,seeds:impl IntoIterator<Item=CommandId>) -> BTreeSet<CommandId> {
        let mut pending=seeds.into_iter().collect::<Vec<_>>();
        let mut seen=BTreeSet::new();
        let mut links=BTreeSet::new();
        while let Some(id)=pending.pop() {
            if !seen.insert(id) {continue;}
            for link in self.command_links.get(&id).into_iter().flatten() {
                if links.insert(link) {pending.extend(self.links[link].iter().copied());}
            }
        }
        seen
    }
    pub(super) fn replace(&mut self,changed:Vec<CommandId>,fresh:Vec<Sample>,
        previous:Option<&Assignments>,next:&Assignments) -> Changes {
        let dirty=changed.into_iter().collect::<BTreeSet<_>>();
        let mut changed=dirty.clone();
        changed.extend(fresh.iter().map(|sample|sample.command));
        let mut prompt_seeds=BTreeSet::new();
        if let Some(previous)=previous {
            if !std::ptr::eq(previous,next) {
                for id in previous.identities.keys().chain(next.identities.keys())
                    .chain(previous.owners.keys()).chain(next.owners.keys()) {
                    if previous.identities.get(id)!=next.identities.get(id)
                        || previous.owners.get(id)!=next.owners.get(id) {
                        changed.insert(*id);
                    }
                }
                for message in previous.prompts.keys().chain(next.prompts.keys()) {
                    if previous.prompts.get(message)!=next.prompts.get(message) {
                        for assignments in [previous,next] {
                            if let Some(project)=assignments.prompts.get(message)
                                .and_then(|id|assignments.identities.get(id)).map(|v|v.0) {
                                if let Some(ids)=self.links.get(&Link::Message(project,message.clone())) {
                                    prompt_seeds.extend(ids);
                                }
                            }
                        }
                    }
                }
                // An execution can be assigned by a user message archived by
                // another command, even when it has no samples of its own.
                for id in &changed {
                    for assignments in [previous,next] {
                        if let Some((project,_,_))=assignments.identities.get(id) {
                            if let Some(ids)=self.links.get(&Link::Message(*project,agent_message_id(*id))) {
                                prompt_seeds.extend(ids);
                            }
                        }
                    }
                }
            }
        }
        let mut affected=self.connected(changed.iter().copied().chain(prompt_seeds));
        let mut fresh_by_command=BTreeMap::<_,Vec<_>>::new();
        for sample in fresh {fresh_by_command.entry(sample.command).or_default().push(sample);}
        // Dirty commands with no new rows are deletions; assignment-only
        // changes retain and relabel their existing samples.
        for id in &changed {
            let mut rows=if dirty.contains(id) || fresh_by_command.contains_key(id) {
                fresh_by_command.remove(id).unwrap_or_default()
            } else {self.samples.remove(id).unwrap_or_default()};
            self.remove(*id);
            if let Some(&(project,root,order))=next.identities.get(id) {
                for row in &mut rows {row.project=project;row.root=root;row.command_order=order;}
                self.insert(*id,rows);
            }
        }
        debug_assert!(fresh_by_command.is_empty(),"Fresh commands must be in the changed set");
        let connected=self.connected(affected.iter().copied().chain(changed));
        affected.extend(connected);
        let groups=affected.iter().filter_map(|id|self.membership.get(id).copied()).collect::<BTreeSet<_>>();
        let mut changes=Changes::default();
        for group in groups {
            if let Some((members,old))=self.groups.remove(&group) {
                for id in members {self.membership.remove(&id);}
                self.intents.replace(group,&old.by_intent,&BTreeMap::new(),&mut changes.intents);
                self.sessions.replace(group,&old.by_session,&BTreeMap::new(),&mut changes.sessions);
                self.executions.replace(group,&old.by_execution,&BTreeMap::new(),&mut changes.executions);
            }
        }
        #[cfg(test)]
        {self.recomputed=affected.clone();}
        while let Some(id)=affected.pop_first() {
            if !self.samples.contains_key(&id) {continue;}
            let members=self.connected([id]);
            for member in &members {affected.remove(member);}
            let group=*members.first().unwrap();
            let rows=members.iter().flat_map(|id|self.samples.get(id).into_iter().flatten().cloned()).collect();
            let totals=aggregate(rows,&next.owners,&next.prompts);
            self.intents.replace(group,&BTreeMap::new(),&totals.by_intent,&mut changes.intents);
            self.sessions.replace(group,&BTreeMap::new(),&totals.by_session,&mut changes.sessions);
            self.executions.replace(group,&BTreeMap::new(),&totals.by_execution,&mut changes.executions);
            for member in &members {self.membership.insert(*member,group);}
            self.groups.insert(group,(members,totals));
        }
        changes
    }

}

pub(super) type Shared=Arc<Mutex<Projection>>;

#[cfg(test)]
mod tests {
    use super::*;
    fn row(command:CommandId,native:&str,message:&str,tokens:u64) -> Sample {
        Sample {project:"00000000-0000-0000-0000-000000000001".parse().unwrap(),
            root:command,command,command_order:1,sequence:1,native_session:Some(native.as_bytes().to_vec()),
            message:message.into(),user:false,created:Some(1),tokens:Some(tokens)}
    }
    fn assignments(rows:&[Sample],ticket:TicketId) -> Assignments {
        Assignments {
            identities:rows.iter().map(|r|(r.command,(r.project,r.root,r.command_order))).collect(),
            owners:rows.iter().map(|r|(r.command,[ticket].into())).collect(),
            prompts:BTreeMap::new(),
        }
    }
    fn equal(actual:&ObservedTokenTotals,rows:Vec<Sample>,assignments:&Assignments) {
        let expected=aggregate(rows,&assignments.owners,&assignments.prompts);
        assert_eq!(serde_json::to_value(actual).unwrap(),serde_json::to_value(expected).unwrap());
    }
    #[test]
    fn stateless_incremental_tokens_corrections_deletion_replay_saturation_and_unrelated_sessions() {
        let (a,b)=(CommandId::new(),CommandId::new());
        let ticket=TicketId::new();
        let mut rows=vec![row(a,"native-a","a",u64::MAX),row(b,"native-b","b",5)];
        let assignments=assignments(&rows,ticket);
        let mut projection=Projection::default();
        let mut totals=ObservedTokenTotals::default();
        projection.replace(vec![a,b],rows.clone(),None,&assignments).publish(&mut totals);
        equal(&totals,rows.clone(),&assignments);
        for value in [7,0,u64::MAX,9] {
            rows[0].tokens=Some(value);
            for _ in 0..2 {
                projection.replace(vec![a],vec![rows[0].clone()],Some(&assignments),&assignments).publish(&mut totals);
                equal(&totals,rows.clone(),&assignments);
                assert!(!projection.recomputed.contains(&b),"Unrelated sessions must not be reaggregated");
            }
        }
        rows[0].tokens=None;
        projection.replace(vec![a],vec![rows[0].clone()],Some(&assignments),&assignments).publish(&mut totals);
        equal(&totals,rows.clone(),&assignments);
        assert!(!totals.by_session.contains_key(&a),"Missing is not a measured zero");
        rows[0].tokens=Some(u64::MAX);
        projection.replace(vec![a],vec![rows[0].clone()],Some(&assignments),&assignments).publish(&mut totals);
        projection.replace(vec![a],vec![],Some(&assignments),&assignments).publish(&mut totals);
        equal(&totals,vec![rows[1].clone()],&assignments);
        assert_eq!(totals.by_intent.get(&ticket),Some(&5));
    }
    #[test]
    fn stateless_incremental_tokens_merge_split_aliases_and_reassign_without_new_measurements() {
        let (a,b,c)=(CommandId::new(),CommandId::new(),CommandId::new());
        let ticket=TicketId::new();
        let other=TicketId::new();
        let mut rows=vec![row(a,"native-a","same-message",10),row(b,"native-b","same-message",20),
            row(c,"native-c","other",30)];
        rows[1].command_order=2;
        rows[2].command_order=3;
        rows[0].native_session=None;
        let mut assignments=assignments(&rows,ticket);
        let mut projection=Projection::default();
        let mut totals=ObservedTokenTotals::default();
        projection.replace(vec![a,b,c],rows.clone(),None,&assignments).publish(&mut totals);
        equal(&totals,rows.clone(),&assignments);
        rows[1].message="different-message".into();
        projection.replace(vec![b],vec![rows[1].clone()],Some(&assignments),&assignments).publish(&mut totals);
        equal(&totals,rows.clone(),&assignments);
        assert!(!projection.recomputed.contains(&c));
        let previous=assignments.clone();
        assignments.owners.insert(a,[other].into());
        projection.replace(vec![],vec![],Some(&previous),&assignments).publish(&mut totals);
        equal(&totals,rows.clone(),&assignments);
        assert!(!projection.recomputed.contains(&b));
        assert!(!projection.recomputed.contains(&c));
        rows[0].native_session=Some(b"native-b".to_vec());
        projection.replace(vec![a],vec![rows[0].clone()],Some(&assignments),&assignments).publish(&mut totals);
        equal(&totals,rows.clone(),&assignments);
        assert!(!projection.recomputed.contains(&c));
    }
    #[test]
    fn stateless_incremental_tokens_reassign_prompt_archived_by_another_command() {
        let (a,b)=(CommandId::new(),CommandId::new());
        let ticket=TicketId::new();
        let other=TicketId::new();
        let mut prompt=row(a,"native-a",&agent_message_id(b),0);
        prompt.user=true;prompt.tokens=None;
        let answer=row(a,"native-a","answer",10);
        let mut assignments=assignments(&[answer.clone()],ticket);
        assignments.identities.insert(b,(answer.project,b,2));
        assignments.owners.insert(b,[other].into());
        assignments.prompts.insert(agent_message_id(b),b);
        let rows=vec![prompt,answer];
        let mut projection=Projection::default();
        let mut totals=ObservedTokenTotals::default();
        projection.replace(vec![a],rows.clone(),None,&assignments).publish(&mut totals);
        equal(&totals,rows.clone(),&assignments);
        let previous=assignments.clone();
        assignments.owners.insert(b,[ticket].into());
        projection.replace(vec![],vec![],Some(&previous),&assignments).publish(&mut totals);
        equal(&totals,rows,&assignments);
        assert_eq!(totals.by_intent.get(&ticket),Some(&10));
        assert!(!totals.by_intent.contains_key(&other));
    }
}
