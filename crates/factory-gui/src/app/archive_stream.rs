use super::*;

/// Native message identity and archive sequence are separate: streamed revisions
/// replace one message, while version mode retains every distinct sequence.
/// Keep lookup work proportional to the pushed window, not the loaded history.
#[derive(Default)]
pub(super) struct ArchiveIndex {
    messages: std::collections::HashMap<String, usize>,
    sequences: std::collections::HashSet<u64>,
    len: usize,
    versions: bool,
}

impl ArchiveIndex {
    fn rebuild(&mut self, values: &mut Vec<std::sync::Arc<ArchivedMessage>>, versions: bool) {
        self.messages.clear();
        self.sequences.clear();
        for (index, entry) in values.iter().enumerate() {
            if let Some(id) = entry.message["id"].as_str() {
                let position = self.messages.entry(id.to_owned()).or_insert(index);
                if values[*position].sequence < entry.sequence {
                    *position = index;
                }
            }
        }
        if !versions {
            let mut index = 0;
            values.retain(|entry| {
                let keep = entry.message["id"]
                    .as_str()
                    .is_none_or(|id| self.messages.get(id) == Some(&index));
                index += 1;
                keep
            });
        }
        self.messages.clear();
        for (index, entry) in values.iter().enumerate() {
            self.sequences.insert(entry.sequence);
            if !versions {
                if let Some(id) = entry.message["id"].as_str() {
                    self.messages.insert(id.to_owned(), index);
                }
            }
        }
        self.len = values.len();
        self.versions = versions;
    }

    fn merge(
        &mut self,
        values: &mut Vec<std::sync::Arc<ArchivedMessage>>,
        entry: &ArchivedMessage,
    ) {
        if self.sequences.contains(&entry.sequence) {
            return;
        }
        let message = (!self.versions)
            .then(|| entry.message["id"].as_str())
            .flatten();
        if let Some(&index) = message.and_then(|id| self.messages.get(id)) {
            if values[index].sequence >= entry.sequence {
                return;
            }
            self.sequences.remove(&values[index].sequence);
            values[index] = std::sync::Arc::new(entry.clone());
        } else {
            if let Some(id) = message {
                self.messages.insert(id.to_owned(), values.len());
            }
            values.push(std::sync::Arc::new(entry.clone()));
        }
        self.sequences.insert(entry.sequence);
        self.len = values.len();
    }
}

impl App {
    pub(crate) fn archive_event(&mut self, event: Option<&FactoryEvent>) {
        let Some(event) = event else {
            self.factory_flow.archive_changed(None);
            // Subscribe first, then reconcile once after a connection opens.
            for tab in &mut self.tabs {
                tab.archive_refresh.extend(tab.initialized.iter().copied());
                tab.archive_refresh
                    .extend(tab.archive_errors.keys().copied());
                tab.archive_retry = None;
            }
            return;
        };
        if event.kind != "archive.updated" {
            return;
        }
        let Ok(id) = event.aggregate_id.parse::<CommandId>() else {
            return;
        };
        let Some(window) = event
            .payload
            .get("archive")
            .cloned()
            .and_then(|v| serde_json::from_value::<ArchiveWindow>(v).ok())
        else {
            self.factory_flow.archive_changed(Some(id));
            return;
        };
        crate::overview::push_activity(self, id, &window);
        let Some(snapshot) = self.snapshot.as_deref() else {
            return;
        };
        for tab in &mut self.tabs {
            if tab.archive_sources(snapshot).contains(&id)
                || tab.archives.contains_key(&id)
                || snapshot.tickets.iter().any(|ticket| {
                    Some(ticket.id) == tab.intent && ticket.execution_command == Some(id)
                })
            {
                // A push is independent of the selected tab and of any
                // in-flight initial read. It never consumes that read's cursor.
                tab.merge_archive_window(id, &window, tab.initialized.contains(&id));
            }
        }
    }
}

impl SessionTab {
    pub(crate) fn merge_archive_window(&mut self, id: CommandId, p: &ArchiveWindow, advance: bool) {
        self.archive_errors.remove(&id);
        if self.archives.values().all(Vec::is_empty) && !p.entries.is_empty() {
            self.scroll_to_end = true;
        }
        if advance {
            self.cursors
                .entry(id)
                .and_modify(|cursor| *cursor = (*cursor).max(p.next_after))
                .or_insert(p.next_after);
        }
        if let Some(status) = &p.status {
            if self.statuses.get(&id).is_none_or(|old| {
                old.revision < status.revision
                    || old.revision == status.revision
                        && (!old.final_scan_complete || status.final_scan_complete)
            }) {
                self.statuses.insert(id, status.clone());
            }
        }
        let values = self.archives.entry(id).or_default();
        let index = self.archive_indices.entry(id).or_default();
        if index.len != values.len() || index.versions != self.show_versions {
            index.rebuild(values, self.show_versions);
        }
        for entry in &p.entries {
            let message_id = entry.message["id"].as_str().unwrap_or("").to_string();
            if !self.show_versions
                && self
                    .position_observed_at
                    .get(&message_id)
                    .is_none_or(|seen| *seen <= p.latest_sequence)
            {
                self.message_positions.insert(
                    message_id.clone(),
                    p.positions
                        .get(&entry.sequence)
                        .copied()
                        .unwrap_or(entry.sequence),
                );
                self.position_observed_at
                    .insert(message_id.clone(), p.latest_sequence);
            }
            index.merge(values, entry);
        }
    }
}

#[cfg(test)]
#[path = "../../tests/unit/app/archive_stream_tests.rs"]
mod tests;
