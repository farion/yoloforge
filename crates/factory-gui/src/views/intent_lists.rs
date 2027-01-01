use super::*;

impl App {
    pub(super) fn tasks(&mut self, ui: &mut egui::Ui) {
        if self
            .settings
            .offline_tasks
            .iter()
            .any(|t| t.draft.server == self.server)
        {
            egui::ScrollArea::vertical()
                .id_salt("offline-sync-tasks")
                .max_height(220.0)
                .show(ui, |ui| {
                    crate::offline::local_tasks(ui, self);
                });
        }
        let Some(s) = self.snapshot.clone() else {
            return;
        };
        let Some(project) = self.settings.project else {
            return;
        };
        if let Some(id) = self.detail {
            self.task_details(ui, id);
            return;
        }
        // Hide only the row, not the stored draft, while it is being queued.
        let queuing = match &self.dialog {
            Some(Dialog::TaskEditing {
                id,
                request,
                enqueue: true,
            }) if self.in_flight.contains(request) => Some(*id),
            Some(Dialog::TaskQueue(task)) if task.draft.server == self.server => task
                .draft
                .ticket
                .filter(|_| task.request.is_none_or(|id| self.in_flight.contains(&id))),
            Some(Dialog::Task(task)) if task.draft.server == self.server => {
                let submitting = task.request.is_some_and(|id| {
                    self.in_flight.contains(&id)
                        && self.settings.pending.iter().any(|r| {
                            r.id == id
                                && crate::model_settings::pending_task(&r.path, &r.body).is_some()
                                && r.body.get("submission").unwrap_or(&r.body)["draft"].as_bool()
                                    == Some(false)
                        })
                });
                task.draft.ticket.filter(|_| submitting)
            }
            _ => None,
        };
        let all = s
            .tickets
            .iter()
            .filter(|t| {
                t.project_id == project
                    && !(t.status == TicketState::Draft && queuing == Some(t.id))
                    && !self.intent_archive_refs.contains(&t.id)
            })
            .collect::<Vec<_>>();
        if self.task_filter > 2 {
            self.task_filter = 0;
        }
        let mut counts = [0; 3];
        let indexed = s
            .server_capabilities
            .iter()
            .any(|c| c == factory_protocol::desktop_reads::CAPABILITY);
        let buckets = all
            .iter()
            .map(|ticket| {
                let bucket = if indexed {
                    TaskBucket::ALL[self.task_filter]
                } else {
                    task_bucket(&s, ticket)
                };
                counts[bucket.index()] += 1;
                (ticket.id, bucket)
            })
            .collect::<std::collections::BTreeMap<_, _>>();
        let archive = s
            .intent_archive
            .as_ref()
            .map(|projects| projects.get(&project).copied().unwrap_or_default());
        if let Some(summary) = archive {
            counts[TaskBucket::Archive.index()] = summary.count;
        }
        if indexed {
            if let Some(count) = self
                .desktop_window
                .as_ref()
                .and_then(|(_, _, _, counts, _)| counts.iter().find(|c| c.project_id == project))
            {
                counts = [count.active, count.draft, count.archive];
            }
        }
        let tabs = TaskBucket::ALL.map(|bucket| (bucket.title(), counts[bucket.index()]));
        design::section_toolbar(
            ui,
            "task",
            &mut self.query,
            crate::tr!("Aufgaben durchsuchen …"),
            &tabs,
            &mut self.task_filter,
        );
        if indexed
            && self
                .desktop_window
                .as_ref()
                .is_none_or(|(query, _, _, _, _)| {
                    query.view != "tasks"
                        || query.project != Some(project)
                        || query.bucket.as_str()
                            != match self.task_filter {
                                1 => "draft",
                                2 => "archive",
                                _ => "active",
                            }
                        || query.q != self.query
                })
        {
            #[cfg(test)]
            ui.ctx()
                .data_mut(|d| d.insert_temp(egui::Id::new("test-view-loading"), true));
            crate::skeleton::show(ui, crate::skeleton::Kind::Intents);
            return;
        }
        if indexed && self.task_filter == TaskBucket::Archive.index() {
            self.scrolling_indexed_archive(ui, &s, project);
            return;
        }
        if let Some(summary) = archive.filter(|_| self.task_filter == TaskBucket::Archive.index()) {
            self.paged_intent_archive(ui, &s, project, summary);
            return;
        }
        let needle = if indexed {
            String::new()
        } else {
            self.query.to_lowercase()
        };
        let mut tasks = all
            .into_iter()
            .filter(|t| {
                buckets[&t.id].index() == self.task_filter
                    && (needle.is_empty()
                        || t.title.to_lowercase().contains(&needle)
                        || t.intent_title
                            .as_deref()
                            .is_some_and(|title| title.to_lowercase().contains(&needle))
                        || t.key.to_lowercase().contains(&needle)
                        || t.description.to_lowercase().contains(&needle)
                        || t.prompt
                            .as_deref()
                            .is_some_and(|prompt| prompt.to_lowercase().contains(&needle)))
            })
            .collect::<Vec<_>>();
        if indexed {
            // Keep the SQL keyset order across page boundaries.
            tasks.sort_by_key(|t| std::cmp::Reverse((t.created_unix_ms, t.id)));
        } else {
            tasks.sort_by_key(|t| {
                (
                    t.status != TicketState::ReworkQueued,
                    std::cmp::Reverse(t.created_unix_ms),
                )
            });
        }
        if tasks.is_empty() {
            let message = if !needle.is_empty() {
                crate::tr!("Keine passenden Aufgaben")
            } else {
                match self.task_filter {
                    1 => crate::tr!("Keine Entwürfe"),
                    2 => crate::tr!("Keine archivierten Aufgaben"),
                    _ => crate::tr!("Keine Aufgaben"),
                }
            };
            design::list_empty_state(ui, Page::Tasks.icon(), message);
            return;
        }
        let list_key = format!("tasks/{project}/{}", self.task_filter);
        let mut list = self.take_list(
            &list_key,
            hash_of((
                self.settings.hide_intent_session_activity,
                tasks
                    .iter()
                    .map(|t| {
                        (
                            t.id,
                            &t.key,
                            t.revision.0,
                            task_display_status(&s, t),
                            task_tokens(&s, t),
                            s.intent_line_counts.get(&t.id),
                        )
                    })
                    .collect::<Vec<_>>(),
            )),
        );
        let mut scroll = crate::list_scroll::Scroll::prepare(
            ui,
            self.desktop_scroll_scope(),
            tasks.iter().map(|t| t.id.to_string()).collect(),
        );
        if scroll.inserted > 0 {
            list.list.items_inserted_at_start(scroll.inserted);
        }
        let mut area = egui::ScrollArea::vertical()
            .id_salt(("tasks", project, self.task_filter))
            .auto_shrink([false, false])
            .animated(false);
        if let Some(offset) = scroll.offset {
            area = area.vertical_scroll_offset(offset);
        }
        let output = area.show(ui, |ui| {
            let visible = list.list.ui_custom_layout(ui, tasks.len(), |ui, index| {
                let t = tasks[index];
                let start = ui.next_widget_position().y;
                ui.push_id(t.id, |ui| {
                    let (color, border, working, offline) =
                        crate::overview::intent_card_appearance(&s, t);
                    let gear_angle = working.then(|| {
                        if intent_analyzing(t) {
                            analysis_gear_angle(
                                ui,
                                self.online && self.factory_flow.animations_enabled(),
                            )
                        } else {
                            0.0
                        }
                    });
                    let draft = t.status == TicketState::Draft;
                    let has_accept = t.status.permits("accept");
                    let width = ui.available_width()
                        - if has_accept {
                            design::INTENT_ACCEPT_WIDTH + design::INTENT_ACCEPT_GAP
                        } else {
                            0.0
                        };
                    let card = ui
                        .scope(|ui| {
                            ui.set_width(width);
                            design::intent_list_card(ui, border, true, |ui| {
                                let status = crate::overview::intent_status_label(&s, t);
                                let (_title, _pills) = design::intent_list_header(
                                    ui,
                                    &t.key,
                                    &task_intent_text(t),
                                    None,
                                    |ui, width| {
                                        design::IntentCardPill::status(
                                            ui, "", &status, color, gear_angle, width,
                                        )
                                        .with_runner(offline)
                                    },
                                    |_| {},
                                );
                                #[cfg(test)]
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(
                                        egui::Id::new(("test-task-row-title", t.id)),
                                        _title.rect,
                                    );
                                    if let Some(pills) = _pills {
                                        d.insert_temp(
                                            egui::Id::new(("test-task-row-pills", t.id)),
                                            pills.rect,
                                        );
                                    }
                                });
                                if let Some(explanation) = design::card_explanation(
                                    &task_display_status(&s, t),
                                    &crate::model::intent_status_description(&s, t),
                                ) {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(explanation)
                                                .size(design::LIST_CARD_DETAIL_SIZE)
                                                .color(offline.color(color)),
                                        )
                                        .selectable(false),
                                    );
                                }
                                if let Some(stats) =
                                    design::acceptance_stats(ui, &s, t, ui.available_width())
                                {
                                    ui.label(stats);
                                }
                                let attachments = self
                                    .desktop_attachments
                                    .get(&t.id)
                                    .copied()
                                    .unwrap_or(t.images.len() + t.files.len());
                                let command = crate::overview::overview_activity_run(&s, t)
                                    .or_else(|| task_command(&s, t));
                                self.card_cli_preview(
                                    ui,
                                    &s,
                                    command,
                                    s.intent_integration_activity
                                        .get(&t.id)
                                        .map_or(&[], |activity| activity.git_commands.as_slice()),
                                    self.settings.hide_intent_session_activity,
                                );
                                let metadata = self.card_runner_model(&s, command, t.project_id);
                                ui.scope(|ui| {
                                    design::intent_list_footer(
                                        ui,
                                        offline.metadata(metadata),
                                        crate::overview::intent_milestones(t, offline),
                                        self.online && self.factory_flow.animations_enabled(),
                                    )
                                })
                                .response
                                .on_hover_text(format!(
                                    "{attachments} · {}",
                                    timestamp(t.created_unix_ms)
                                ));
                            })
                        })
                        .inner;
                    if has_accept {
                        let rect = egui::Rect::from_min_size(
                            card.rect.right_top() + egui::vec2(design::INTENT_ACCEPT_GAP, 0.0),
                            egui::vec2(design::INTENT_ACCEPT_WIDTH, card.rect.height()),
                        );
                        let mut action_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt(("list-accept", t.id))
                                .max_rect(rect),
                        );
                        self.intent_accept_button(&mut action_ui, &s, t);
                        ui.expand_to_include_rect(rect);
                    }
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new(("test-task-card", t.id)), card.rect)
                    });
                    if card.clicked() {
                        if !draft {
                            self.view_intent(t.id);
                        } else if !self.online
                            || self.settings.task_drafts.iter().any(|d| {
                                d.server == self.server
                                    && d.ticket == Some(t.id)
                                    && d.queue_resolution.is_some()
                            })
                        {
                            // Keep the conflict recovery actions reachable even without a card menu.
                            self.detail = Some(t.id);
                        } else {
                            self.edit_task(t.id);
                        }
                    }
                });
                scroll.record(
                    &t.id.to_string(),
                    start,
                    ui.next_widget_position().y - start,
                );
                1
            });
            if visible.item_range.end == tasks.len() && self.backend.loading_more_desktop_rows() {
                crate::skeleton::tail(ui, crate::skeleton::Kind::Intents);
            }
        });
        let edge = scroll.finish(ui, &output);
        self.load_scroll_edge(edge);
        self.put_list(list_key, list);
    }

    pub(crate) fn desktop_scroll_scope(&self) -> u64 {
        // The current view owns the anchor even before its network page arrives.
        // Reusing the previous view's anchor can clip the first rows after a
        // view/filter switch (and legacy snapshots have no desktop_window).
        hash_of((
            self.server.clone(),
            self.page(),
            self.settings.project,
            self.query.clone(),
            self.task_filter,
            self.sessions_closed,
            self.desktop_window.as_ref().map(|(query, _, _, _, _)| {
                format!("{:?}", crate::scroll_window::scope(query.clone()))
            }),
        ))
    }

    pub(crate) fn load_scroll_edge(&mut self, edge: Option<crate::list_scroll::Edge>) {
        if !self.online {
            return;
        }
        let Some((_, next, sequence, _, previous)) = self.desktop_window.clone() else {
            return;
        };
        match edge {
            Some(crate::list_scroll::Edge::Older) => {
                if next.is_some() || sequence.is_some() {
                    self.backend.next_desktop_page(next, sequence);
                } else if let Some(page) = self.desktop_pages.last() {
                    self.backend.revisit_desktop_page(page.query.clone());
                }
            }
            Some(crate::list_scroll::Edge::FillOlder) => {
                if self.desktop_cached_pages < crate::scroll_window::MAX_PAGES {
                    self.backend.next_desktop_page(next, sequence);
                }
            }
            Some(crate::list_scroll::Edge::Newer) => {
                if let Some(previous) = previous {
                    self.backend.previous_desktop_page(previous);
                } else if let Some(page) = self.desktop_pages.first() {
                    self.backend.revisit_desktop_page(page.query.clone());
                }
            }
            Some(crate::list_scroll::Edge::Visible(key)) => {
                if let Some(page) = self
                    .desktop_pages
                    .iter()
                    .find(|page| page.keys.contains(&key))
                {
                    self.backend.revisit_desktop_page(page.query.clone());
                }
            }
            None => {}
        }
    }

    pub(super) fn scrolling_indexed_archive(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        project: ProjectId,
    ) {
        let mut rows: Vec<_> = snapshot
            .tickets
            .iter()
            .filter(|t| t.project_id == project && self.desktop_attachments.contains_key(&t.id))
            .map(|t| IntentArchiveRow {
                id: t.id,
                key: t.key.clone(),
                title: t.title.clone(),
                intent_title: t.intent_title.clone(),
                has_prompt: t.prompt.is_some(),
                preview: t.description.clone(),
                status: t.status,
                state_changed_unix_ms: t.state_changed_unix_ms,
                execution_command: t.execution_command,
                created_unix_ms: t.created_unix_ms,
                attachment_count: self.desktop_attachments[&t.id],
            })
            .collect();
        rows.sort_by_key(|r| std::cmp::Reverse((r.created_unix_ms, r.id)));
        if rows.is_empty() {
            design::list_empty_state(
                ui,
                Page::Tasks.icon(),
                if self.query.is_empty() {
                    crate::tr!("Keine archivierten Aufgaben")
                } else {
                    crate::tr!("Keine passenden Aufgaben")
                },
            );
            return;
        }
        let mut scroll = crate::list_scroll::Scroll::prepare(
            ui,
            self.desktop_scroll_scope(),
            rows.iter().map(|r| r.id.to_string()).collect(),
        );
        let list_key = format!("archive/{project}");
        let mut list = self.take_list(
            &list_key,
            hash_of((
                rows.first().map(|row| row.id),
                &self.query,
                self.settings.hide_intent_session_activity,
            )),
        );
        if scroll.inserted > 0 {
            list.list.items_inserted_at_start(scroll.inserted);
        }
        let mut area = egui::ScrollArea::vertical()
            .id_salt(("indexed-intent-archive", project))
            .auto_shrink([false, false])
            .animated(false);
        if let Some(offset) = scroll.offset {
            area = area.vertical_scroll_offset(offset);
        }
        let more = self.backend.loading_more_desktop_rows();
        // Reserve the tail while another page exists, so starting a read does
        // not change scroll geometry or move the last real row.
        let tail = self
            .desktop_window
            .as_ref()
            .is_some_and(|(_, next, sequence, _, _)| next.is_some() || sequence.is_some());
        let output = area.show(ui, |ui| {
            // Rows own their trailing gap; skip-ahead must not add another one.
            ui.spacing_mut().item_spacing.y = 0.0;
            list.list
                .ui_custom_layout(ui, rows.len() + usize::from(tail), |ui, index| {
                    if index == rows.len() {
                        let (_, rect) = ui.allocate_space(egui::vec2(ui.available_width(), 112.0));
                        if more {
                            crate::skeleton::paint(ui, rect, crate::skeleton::Kind::Intents);
                        }
                        return 1;
                    }
                    let start = ui.next_widget_position().y;
                    self.intent_archive_row(ui, snapshot, project, &rows[index]);
                    scroll.record(
                        &rows[index].id.to_string(),
                        start,
                        ui.next_widget_position().y - start,
                    );
                    1
                });
        });
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                egui::Id::new("test-indexed-archive-scroll"),
                (
                    output.id,
                    output.state,
                    output.content_size,
                    output.inner_rect,
                ),
            )
        });
        let edge = scroll.finish(ui, &output);
        self.load_scroll_edge(edge);
        self.put_list(list_key, list);
    }

    pub(super) fn paged_intent_archive(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        project: ProjectId,
        summary: IntentArchiveSummary,
    ) {
        let now = std::time::Instant::now();
        if self
            .intent_archive
            .select(project, &self.query, self.online, summary, now)
        {
            self.backend.cancel_intent_archive_read();
            self.opening_archived_intent = None;
        }
        if let Some(delay) = self.intent_archive.debounce_remaining(now) {
            ui.ctx().request_repaint_after(delay);
        }
        let mut visible_end = 0;
        if self.intent_archive.failed && ui.button(crate::tr!("Erneut versuchen")).clicked() {
            self.intent_archive.failed = false;
        }
        if !self.intent_archive.rows.is_empty() {
            let len = self.intent_archive.rows.len();
            let key = format!("archive-legacy/{project}");
            let mut list = self.take_list(
                &key,
                hash_of((
                    self.intent_archive.generation,
                    self.settings.hide_intent_session_activity,
                )),
            );
            egui::ScrollArea::vertical()
                .id_salt(("intent-archive", self.intent_archive.generation))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let visible = list.list.ui_custom_layout(ui, len, |ui, index| {
                        let row = self.intent_archive.rows[index].clone();
                        self.intent_archive_row(ui, snapshot, project, &row);
                        1
                    });
                    visible_end = visible.item_range.end;
                });
            self.put_list(key, list);
        }
        if let Some((project, query)) = self.intent_archive.request(visible_end, now) {
            let request = self.next_request;
            self.next_request += 1;
            if self.backend.intent_archive_page(project, query, request) {
                self.intent_archive.pending = Some(request);
            }
        }
        if !self.intent_archive.rows.is_empty() && self.intent_archive.pending.is_some() {
            crate::skeleton::tail(ui, crate::skeleton::Kind::Intents);
        }
        if self.intent_archive.rows.is_empty() {
            if self.intent_archive.pending.is_some()
                || self.intent_archive.debounce_remaining(now).is_some()
            {
                crate::skeleton::show(ui, crate::skeleton::Kind::Intents);
            } else if !self.intent_archive.failed {
                let message = if !self.online {
                    crate::tr!("Keine Treffer im lokalen Archiv-Cache")
                } else if self.query.is_empty() {
                    crate::tr!("Keine archivierten Aufgaben")
                } else {
                    crate::tr!("Keine passenden Aufgaben")
                };
                design::list_empty_state(ui, Page::Tasks.icon(), message);
            }
        }
    }

    pub(super) fn intent_archive_row(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        project: ProjectId,
        row: &IntentArchiveRow,
    ) {
        let title = row.intent_title.clone().unwrap_or_else(|| {
            if row.has_prompt {
                crate::tr!("Intent wird bearbeitet...").into()
            } else if row.title.trim().is_empty() {
                design::elide_first_line(&row.preview, 80)
            } else {
                row.title.clone()
            }
        });
        let status = if crate::i18n::is_german() {
            row.status.label_de()
        } else {
            row.status.label_en()
        };
        let tokens = snapshot.token_totals.by_intent.get(&row.id).copied();
        let clickable = self.online && self.opening_archived_intent.is_none();
        let color = intent_wait_color(row.status, row.state_changed_unix_ms);
        let card = design::intent_list_card(ui, color.gamma_multiply(0.8), clickable, |ui| {
            design::intent_list_header(
                ui,
                &row.key,
                &title,
                None,
                |ui, width| design::IntentCardPill::status(ui, "", status, color, None, width),
                |_| {},
            );
            let ticket = snapshot.tickets.iter().find(|ticket| ticket.id == row.id);
            let description = ticket
                .map(|ticket| crate::model::intent_status_description(snapshot, ticket))
                .unwrap_or_else(|| status.to_owned());
            ui.colored_label(color, description);
            let stats = design::card_stats(
                ui,
                tokens,
                snapshot.intent_line_counts.get(&row.id),
                ui.available_width(),
            );
            ui.label(stats);
            let command = row
                .execution_command
                .and_then(|id| snapshot.commands.iter().find(|run| run.id == id));
            self.card_cli_preview(
                ui,
                snapshot,
                command,
                &[],
                self.settings.hide_intent_session_activity,
            );
            let metadata = self.card_runner_model(snapshot, command, project);
            ui.scope(|ui| {
                design::intent_list_footer(
                    ui,
                    metadata,
                    design::IntentMilestones::new(row.status, false),
                    false,
                )
            })
            .response
            .on_hover_text(format!(
                "{} · {}",
                row.attachment_count,
                timestamp(row.created_unix_ms)
            ));
        });
        #[cfg(test)]
        ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-archive-row", row.id)), card.rect));
        if clickable && card.clicked() {
            if snapshot
                .server_capabilities
                .iter()
                .any(|c| c == factory_protocol::desktop_reads::CAPABILITY)
            {
                self.view_intent(row.id);
            } else {
                self.open_intent_archive_row(project, row.id);
            }
        }
    }
}
#[cfg(test)]
#[path = "../../tests/unit/views/archive_line_counts.rs"]
mod line_count_tests;
