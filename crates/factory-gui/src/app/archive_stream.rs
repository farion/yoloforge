use super::*;

impl App {
    pub(crate) fn archive_event(&mut self, event:Option<&FactoryEvent>) {
        let Some(event)=event else {
            // Subscribe first, then reconcile once after a connection opens.
            for tab in &mut self.tabs {
                tab.archive_refresh.extend(tab.initialized.iter().copied());
                tab.archive_refresh.extend(tab.archive_errors.keys().copied());
                tab.archive_retry=None;
            }
            return;
        };
        if event.kind!="archive.updated" {return;}
        let Ok(id)=event.aggregate_id.parse::<CommandId>() else {return;};
        let Some(window)=event.payload.get("archive").cloned()
            .and_then(|v|serde_json::from_value::<ArchiveWindow>(v).ok()) else {return;};
        let Some(snapshot)=self.snapshot.as_deref() else {return;};
        for tab in &mut self.tabs {
            if tab.archive_sources(snapshot).contains(&id) || tab.archives.contains_key(&id)
                || snapshot.tickets.iter().any(|ticket|Some(ticket.id)==tab.intent && ticket.execution_command==Some(id)) {
                // A push is independent of the selected tab and of any
                // in-flight initial read. It never consumes that read's cursor.
                tab.merge_archive_window(id,&window,tab.initialized.contains(&id));
            }
        }
    }
}

impl SessionTab {
    pub(crate) fn merge_archive_window(&mut self,id:CommandId,p:&ArchiveWindow,advance:bool) {
        self.archive_errors.remove(&id);
        if self.archives.values().all(Vec::is_empty) && !p.entries.is_empty() {
            self.scroll_to_end=true;
        }
        if advance {
            self.cursors.entry(id).and_modify(|cursor|*cursor=(*cursor).max(p.next_after)).or_insert(p.next_after);
        }
        if let Some(status)=&p.status {
            if self.statuses.get(&id).is_none_or(|old|old.revision<status.revision
                || old.revision==status.revision && (!old.final_scan_complete || status.final_scan_complete)) {
                self.statuses.insert(id,status.clone());
            }
        }
        let values=self.archives.entry(id).or_default();
        for entry in &p.entries {
            let message_id=entry.message["id"].as_str().unwrap_or("").to_string();
            if !self.show_versions && self.position_observed_at.get(&message_id).is_none_or(|seen|*seen<=p.latest_sequence) {
                self.message_positions.insert(message_id.clone(),p.positions.get(&entry.sequence).copied().unwrap_or(entry.sequence));
                self.position_observed_at.insert(message_id.clone(),p.latest_sequence);
            }
            if !self.show_versions {
                if values.iter().any(|old|old.message["id"]==message_id && old.sequence>=entry.sequence) {continue;}
                values.retain(|old|old.message["id"]!=message_id);
            }
            if !values.iter().any(|old|old.sequence==entry.sequence) {
                values.push(std::sync::Arc::new(entry.clone()));
            }
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/app/archive_stream_tests.rs"]
mod tests;
