//! A bounded window, not a growing history of rows or page cursors.
use std::collections::{HashSet, VecDeque};
use factory_protocol::desktop_reads::{ViewQuery, ViewResponse};

pub(crate) const MAX_PAGES: usize = 3;

#[derive(Clone)]
pub(crate) struct PageView {
    pub query: ViewQuery,
    pub keys: Vec<String>,
}

pub(crate) fn scope(mut query: ViewQuery) -> ViewQuery {
    query.before_key=None;
    query.before_id=None;
    query.before_sequence=None;
    query.reverse=false;
    query
}

#[derive(Default)]
pub(crate) struct Window {
    pages: VecDeque<(ViewQuery, ViewResponse)>,
}

impl Window {
    pub fn views(&self) -> Vec<PageView> {
        self.pages.iter().enumerate().map(|(index,(query,page))| {
            let mut query=query.clone();
            if index>0 {
                let previous=&self.pages[index-1].1;
                query=scope(query);
                query.before_key=previous.next.as_ref().map(|c|c.sort_key);
                query.before_id=previous.next.as_ref().map(|c|c.id.clone());
                query.before_sequence=previous.next_sequence;
            }
            let keys=match query.view.as_str() {
                "sessions"=>page.snapshot.commands.iter().map(|c|c.session_root().to_string())
                    .chain(page.snapshot.directs.iter().map(|d|d.id.to_string())).collect(),
                _=>page.rows.iter().map(|r|r.id.to_string()).collect(),
            };
            PageView {query,keys}
        }).collect()
    }

    pub fn receive(&mut self, query: &ViewQuery, response: ViewResponse) -> ViewResponse {
        // The backend already collects the full Overview. Do not retain it in
        // the bounded, navigable list window.
        if query.view == "overview" {
            self.pages.clear();
            return response;
        }
        if self.pages.front().is_some_and(|(old,page)|scope(old.clone())!=scope(query.clone())
            || page.snapshot.boot_id!=response.snapshot.boot_id) {
            self.pages.clear();
        }
        let mut merged=response.clone();
        let index=self.pages.iter().position(|(old,_)|old==query)
            .or_else(||self.views().iter().position(|page|page.query==*query));
        if let Some(index)=index {
            self.pages[index]=(query.clone(),response);
        } else if query.reverse {
            self.pages.push_front((query.clone(),response));
            if self.pages.len()>MAX_PAGES {self.pages.pop_back();}
        } else {
            self.pages.push_back((query.clone(),response));
            if self.pages.len()>MAX_PAGES {self.pages.pop_front();}
        }
        if let Some(end)=self.pages.iter().position(|(_,page)|page.next.is_none() && page.next_sequence.is_none()) {
            self.pages.truncate(end+1);
        }
        // Freshly fetched values win over cached duplicates. Only metadata from
        // these three pages is retained; no hidden detail or unbounded bookmarks.
        merge_metadata(&mut merged, self.pages.iter().map(|(_, page)| page));
        merged.rows.sort_by_key(|row|std::cmp::Reverse((row.created_unix_ms,row.id)));
        merged.snapshot.commands.sort_by_key(|c|(c.created_unix_ms,c.id));
        if let Some((_,first))=self.pages.front() {merged.previous=first.previous.clone();}
        if let Some((_,last))=self.pages.back() {
            merged.next=last.next.clone();
            merged.next_sequence=last.next_sequence;
        }
        merged
    }
}

/// Keep the first occurrence of metadata shared by multiple responses.
pub(crate) fn merge_metadata<'a>(
    merged: &mut ViewResponse,
    pages: impl Iterator<Item = &'a ViewResponse> + Clone,
) {
    macro_rules! rows {
        ($target:expr, $source:expr, $key:ident) => {
            let mut seen: HashSet<_> = $target.iter().map(|row| row.$key).collect();
            for row in pages.clone().flat_map($source) {
                if seen.insert(row.$key) {
                    $target.push(row.clone());
                }
            }
        };
    }
    rows!(merged.rows, |page| &page.rows, id);
    let dst = &mut merged.snapshot;
    rows!(dst.commands, |page| &page.snapshot.commands, id);
    rows!(dst.streams, |page| &page.snapshot.streams, id);
    rows!(dst.questions, |page| &page.snapshot.questions, id);
    rows!(dst.intent_problems, |page| &page.snapshot.intent_problems, ticket_id);
    rows!(dst.directs, |page| &page.snapshot.directs, id);
    rows!(dst.controls, |page| &page.snapshot.controls, stream_id);
    rows!(dst.session_closures, |page| &page.snapshot.session_closures, root_command_id);
    rows!(dst.prompt_deliveries, |page| &page.snapshot.prompt_deliveries, prompt_request_id);
    rows!(dst.compactions, |page| &page.snapshot.compactions, command_id);
    rows!(dst.runtime_terminations, |page| &page.snapshot.runtime_terminations, command_id);
    let mut seen: HashSet<_> = dst.manual_sessions.iter().copied().collect();
    dst.manual_sessions.extend(pages.clone().flat_map(|page| &page.snapshot.manual_sessions)
        .copied().filter(|id| seen.insert(*id)));
    macro_rules! map {
        ($target:expr, $source:expr) => {
            for (id, value) in $source {
                $target.entry(id.clone()).or_insert_with(|| value.clone());
            }
        };
    }
    for page in pages {
        let src = &page.snapshot;
        map!(dst.intent_integration_activity,&src.intent_integration_activity);
        map!(dst.token_totals.by_execution,&src.token_totals.by_execution);
        map!(dst.token_totals.by_intent,&src.token_totals.by_intent);
        map!(dst.token_totals.by_session,&src.token_totals.by_session);
        map!(dst.session_titles,&src.session_titles);
        map!(dst.runner_names,&src.runner_names);
        map!(dst.session_activity_unix_ms,&src.session_activity_unix_ms);
        map!(dst.command_failed_unix_ms,&src.command_failed_unix_ms);
        map!(dst.session_states,&src.session_states);
        map!(dst.intent_routing_commands,&src.intent_routing_commands);
        map!(dst.intent_session_activity,&src.intent_session_activity);
        map!(dst.editable_tasks,&src.editable_tasks);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use factory_core::*;
    use factory_protocol::desktop_reads::*;

    fn id(index: u64) -> TicketId {
        format!("00000000-0000-0000-0000-{index:012x}").parse().unwrap()
    }

    pub(crate) fn page(snapshot: &factory_protocol::Snapshot, high: u64) -> ViewResponse {
        let project=ProjectId::new();
        let rows=(high-24..=high).rev().map(|n|IntentRow {
            id:id(n),project_id:project,revision:Revision(1),key:format!("TEST-{n}"),
            title:format!("Intent {n}"),intent_title:None,has_prompt:false,preview:"Preview".into(),
             status:TicketState::Done,draft:false,execution_command:None,requested_session:None,requested_runner:None,
            routing_note:String::new(),priority:1,created_unix_ms:n,updated_unix_ms:n,state_changed_unix_ms:n,attachment_count:0,
        }).collect::<Vec<_>>();
        ViewResponse {
            runner_offline: false,
            overview_counts: None,
            activity_counts: None,
            direct_counts: None,
            navigation: None,
            project_picker: Default::default(),
            snapshot:snapshot.clone(),previous:Some(PageCursor {sort_key:high,id:id(high).to_string()}),
            next:Some(PageCursor {sort_key:high-24,id:id(high-24).to_string()}),next_sequence:None,
            counts:Vec::new(),rows,
        }
    }

    pub(crate) fn snapshot() -> factory_protocol::Snapshot {
        serde_json::from_value(serde_json::json!({
            "protocol_version":1,"server_version":"test","boot_id":BootId::new(),"revision":1,"runners":[]
        })).unwrap()
    }

    #[test]
    fn lazy_scroll_window_stays_bounded_in_both_directions_and_refetches_evicted_pages() {
        let snapshot=snapshot();
        let mut window=Window::default();
        let base=ViewQuery {view:"tasks".into(),bucket:Bucket::Archive,..Default::default()};
        for high in (1000..=2000).step_by(25).collect::<Vec<_>>().into_iter().rev() {
            let query=ViewQuery {before_key:Some(high+1),before_id:Some(id(high+1).to_string()),..base.clone()};
            let view=window.receive(&query,page(&snapshot,high));
            assert!(view.rows.len()<=MAX_PAGES*PAGE_SIZE);
            assert!(window.pages.len()<=MAX_PAGES);
            assert_eq!(view.next.as_ref().unwrap().sort_key,high-24);
        }
        for high in (1075..=2000).step_by(25) {
            let query=ViewQuery {reverse:true,before_key:Some(high-25),before_id:Some(id(high-25).to_string()),..base.clone()};
            let view=window.receive(&query,page(&snapshot,high));
            assert!(view.rows.len()<=MAX_PAGES*PAGE_SIZE);
            assert!(window.pages.len()<=MAX_PAGES);
            assert_eq!(view.previous.as_ref().unwrap().sort_key,high);
            assert_eq!(view.rows[0].created_unix_ms,high);
        }
    }

    #[test]
    fn lazy_scroll_window_replaces_refreshes_and_discards_other_filters_and_server_restarts() {
        let snapshot=snapshot();
        let mut window=Window::default();
        let query=ViewQuery {view:"tasks".into(),..Default::default()};
        window.receive(&query,page(&snapshot,100));
        let mut fresh=page(&snapshot,100);
        fresh.rows[0].title="Updated".into();
        let view=window.receive(&query,fresh);
        assert_eq!(view.rows.len(),25);
        assert_eq!(view.rows[0].title,"Updated");
        let changed=ViewQuery {q:"other".into(),..query};
        let view=window.receive(&changed,page(&snapshot,75));
        assert_eq!(view.rows.len(),25);
        let mut restarted=snapshot.clone();
        restarted.boot_id=BootId::new();
        let query=ViewQuery {before_key:Some(50),before_id:Some(id(50).to_string()),..changed};
        let view=window.receive(&query,page(&restarted,49));
        assert_eq!(view.rows.len(),25);
        assert_eq!(window.pages.len(),1);
    }

    #[test]
    fn lazy_scroll_refresh_reseeks_adjacent_pages_when_new_entries_move_the_boundary() {
        let snapshot=snapshot();
        let mut window=Window::default();
        let base=ViewQuery {view:"tasks".into(),..Default::default()};
        window.receive(&base,page(&snapshot,100));
        let second=ViewQuery {before_key:Some(76),before_id:Some(id(76).to_string()),..base.clone()};
        window.receive(&second,page(&snapshot,75));
        let third=ViewQuery {before_key:Some(51),before_id:Some(id(51).to_string()),..base.clone()};
        window.receive(&third,page(&snapshot,50));
        window.receive(&base,page(&snapshot,102));
        let corrected=window.views()[1].query.clone();
        assert_eq!(corrected.before_key,Some(78));
        window.receive(&corrected,page(&snapshot,77));
        let corrected=window.views()[2].query.clone();
        assert_eq!(corrected.before_key,Some(53));
        let view=window.receive(&corrected,page(&snapshot,52));
        assert_eq!(view.rows.len(),75);
        assert_eq!(window.pages.len(),3);
        assert_eq!(view.rows.iter().map(|r|r.created_unix_ms).collect::<Vec<_>>(),
            (28..=102).rev().collect::<Vec<_>>());
    }
}
