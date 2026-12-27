use super::*;

impl App {
    pub(super) fn receive_session_questions(&mut self, root: CommandId, ids: Vec<QuestionId>, result: Result<Vec<Question>,String>) {
                    if let Some(tab)=self.tabs.iter_mut().find(|tab|tab.root==root) {
                        for id in &ids {tab.question_details_loading.remove(id);}
                        match result {
                            Ok(questions)=>{
                                tab.question_details_failed=false;
                                for question in questions {
                                    if !ids.contains(&question.id) || question_metadata_only(&question) {continue;}
                                    if let Some(current)=self.snapshot.as_mut().and_then(|s|
                                        std::sync::Arc::make_mut(s).questions.iter_mut().find(|q|q.id==question.id)) {
                                        if current.update_seq!=question.update_seq || current.state!=question.state {continue;}
                                        *current=question.clone();
                                    }
                                    tab.remember_question(&question);
                                }
                                if tab.question_details.len()>64 {
                                    let visible=self.snapshot.as_ref().map(|s|s.questions.iter().map(|q|q.id).collect::<BTreeSet<_>>()).unwrap_or_default();
                                    tab.question_details.retain(|id,_|visible.contains(id));
                                }
                            }
                            Err(error)=>{
                                tab.question_details_failed=true;
                                self.notice_error(crate::tr!("Frage konnte nicht geladen werden. Bitte erneut versuchen."));
                                self.record_gui_log(Severity::Error, error);
                            }
                        }
                    }
                }

    pub(super) fn receive_archive(&mut self, id: CommandId, request: u64, mode: ArchiveRead, result: Result<Box<ArchiveWindow>, String>) {
                    let mut failed_history = None;
                    if let Some(index) = self.tabs.iter().position(|tab| tab.loading.get(&id) == Some(&(request, mode))) {
                        let unified_history = crate::intent_history_view::enabled(self, index);
                        let tab = &mut self.tabs[index];
                        tab.loading.remove(&id);
                        let validated = result.and_then(|p| {
                            let valid_cursor = match mode {
                                ArchiveRead::Newer(after) => p.next_before.is_none() && p.next_after >= after
                                    && (!p.more_newer || p.next_after > after)
                                    && p.entries.iter().all(|e|e.sequence>after
                                        || p.next_after>after && p.positions.contains_key(&e.sequence)),
                                ArchiveRead::Older(Some(before)) => !p.more_newer
                                    && p.next_before.is_none_or(|next| next > 0 && next != before),
                                _ => !p.more_newer && p.next_before != Some(0),
                            };
                            if !valid_cursor || p.entries.iter().any(|e| e.sequence == 0 || e.sample_revision == 0)
                            {
                                Err(crate::tr!("Ungültige Archivseite; bisheriger Verlauf bleibt erhalten.").into())
                            } else {
                                Ok(p)
                            }
                        });
                        match validated {
                            Ok(p) => {
                                tab.archive_errors.remove(&id);
                                tab.initialized.insert(id);
                                if !matches!(mode, ArchiveRead::Older(_)) && !p.entries.is_empty()
                                    && tab.archives.values().all(Vec::is_empty)
                                {
                                    // A reopened tab can inherit an egui scroll offset. Start at
                                    // the end again when the first actual messages arrive.
                                    tab.follow = true;
                                    tab.scroll_to_end = true;
                                }
                                if !matches!(mode, ArchiveRead::Newer(_)) {
                                    tab.older_cursors.remove(&id);
                                    if let Some(before) = p.next_before { tab.older_cursors.insert(id, before); }
                                }
                                if matches!(mode, ArchiveRead::Older(_)) && !unified_history {
                                    tab.history_prepended = true;
                                }
                                // An older page can observe a newer server revision. Never advance
                                // the forward cursor (or conclude the live scan) from that page.
                                if !matches!(mode, ArchiveRead::Older(Some(_))) {
                                    tab.cursors.insert(id, p.next_after);
                                    if p.more_newer { tab.next_poll = Instant::now(); }
                                    if let Some(status) = &p.status {
                                        let mut status = status.clone();
                                        status.final_scan_complete &= p.next_after >= p.latest_sequence;
                                        tab.statuses.insert(id, status);
                                    }
                                }
                                let values = tab.archives.entry(id).or_default();
                                let first_load = matches!(mode, ArchiveRead::Latest | ArchiveRead::Older(None)) && values.is_empty();
                                for entry in p.entries {
                                    let message_id =
                                        entry.message["id"].as_str().unwrap_or("").to_string();
                                    let position = p.positions.get(&entry.sequence).copied().unwrap_or(entry.sequence);
                                    // A position repair can arrive with the SAME content
                                    // revision. It is not a new message or a minimum cursor.
                                    if !tab.show_versions && tab.position_observed_at.get(&message_id).is_none_or(|seen|*seen<=p.latest_sequence) {
                                        tab.message_positions.insert(message_id.clone(),position);
                                        tab.position_observed_at.insert(message_id.clone(),p.latest_sequence);
                                    }
                                    if first_load {
                                        values.push(std::sync::Arc::new(entry));
                                        continue;
                                    }
                                    if !tab.show_versions {
                                        if values.iter().any(|old| {
                                            old.message["id"] == message_id
                                                && old.sequence >= entry.sequence
                                        }) {
                                            continue;
                                        }
                                        values.retain(|old| old.message["id"] != message_id);
                                    }
                                    if !values.iter().any(|v| v.sequence == entry.sequence) {
                                        values.push(std::sync::Arc::new(entry));
                                    }
                                }
                            }
                            Err(e) => {
                                if matches!(mode, ArchiveRead::Older(_)) && !unified_history {
                                    self.action_errors.push((crate::overview::now_ms(), e));
                                    if self.action_errors.len() > 50 { self.action_errors.remove(0); }
                                    failed_history = Some(tab.project);
                                } else {
                                    tab.archive_errors.insert(id, e);
                                }
                            }
                        }
                        if let Some(snapshot) = self.snapshot.as_ref().filter(|_| self.online) {
                            tab.start_requested_older(snapshot, &self.backend, &mut self.next_request);
                        }
                    }
                    if let Some(project) = failed_history {
                        self.project_notice(ToastKind::Warning, Some(project),
                            crate::tr!("Ältere OpenCode-Einträge konnten nicht geladen werden. Bitte „Ältere Einträge laden“ erneut wählen. Der bisherige Verlauf bleibt erhalten."));
                    }
                }

    pub(super) fn receive_session_execution(&mut self, root: CommandId, id: CommandId, result: Result<RunnerCommand, String>) {
                    if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.root == root) {
                        tab.execution_details_loading.remove(&id);
                        match result {
                            Ok(command) if command.id == id && (command.session_root() == root
                                || tab.intent.is_some() && tab.intent_history.commands.contains_key(&id)) => {
                                if tab.intent.is_some() && tab.intent_history.commands.contains_key(&id) {
                                    tab.remember_phases([command.clone()]);
                                }
                                if tab.execution_details.len() >= 8 && !tab.execution_details.contains_key(&id) {
                                    if let Some(old) = tab.execution_details.keys().copied().find(|old| *old != id) {
                                        tab.execution_details.remove(&old);
                                    }
                                }
                                tab.execution_details.insert(id, command);
                            }
                            Ok(_) => {}
                            Err(error) => {
                                 self.record_gui_log(Severity::Error,
                                    format!("Session execution {id}: {error}"));
                                self.notice_error(crate::tr!("Archivierter Intent konnte nicht geöffnet werden."));
                            }
                        }
                    }
                }

    pub(super) fn receive_session_context(&mut self, root: CommandId, before: Option<u64>, result: Result<factory_protocol::desktop_reads::SessionContext,String>) {
                    self.session_context_loading.remove(&root);
                    match result {
                        Ok(context) => {
                            self.session_context_errors.remove(&root);
                            if let Some(tab)=self.tabs.iter_mut().find(|tab|tab.root==root) {
                                tab.question_details_failed=false;
                                for question in &context.questions {
                                    if !question_metadata_only(question) {
                                        tab.remember_question(question);
                                    }
                                }
                                if tab.question_details.len()>64 {
                                    let keep=context.questions.iter().map(|q|q.id).collect::<BTreeSet<_>>();
                                    tab.question_details.retain(|id,q|keep.contains(id) || question_blocks_prompt(q));
                                }
                            }
                            self.session_context_loaded.insert(root);
                            if let Some(next)=context.next_before { self.session_context_next.insert(root,next); }
                            else { self.session_context_next.remove(&root); }
                            if let Some(snapshot)=&mut self.snapshot {
                                let snapshot=std::sync::Arc::make_mut(snapshot);
                                let ids=context.commands.iter().map(|c|c.id).collect::<BTreeSet<_>>();
                                if before.is_none() { snapshot.questions.retain(|q|!ids.contains(&q.command_id)); }
                                for command in context.commands {
                                    snapshot.commands.retain(|c|c.id!=command.id);
                                    snapshot.commands.push(command);
                                }
                                snapshot.commands.sort_by_key(|c|(c.created_unix_ms,c.id));
                                for stream in context.streams {
                                    snapshot.streams.retain(|w|w.id!=stream.id);
                                    snapshot.streams.push(stream);
                                }
                                for question in context.questions {
                                    snapshot.questions.retain(|q|q.id!=question.id);
                                    snapshot.questions.push(question);
                                }
                            }
                        }
                        Err(error) => {
                            self.session_context_errors.insert(root, error.clone());
                             self.record_gui_log(Severity::Error, format!("Session context {root}: {error}"));
                            self.notice_error(crate::tr!("Archivierter Intent konnte nicht geöffnet werden."));
                        }
                    }
                }
}
