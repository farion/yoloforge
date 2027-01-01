use super::*;

impl App {
    pub(crate) fn session_list(&mut self, ui: &mut egui::Ui, page: Page) {
        let controllers = page != Page::Sessions;
        let Some(s) = self.snapshot.clone() else {
            return;
        };
        let Some(project) = self.settings.project else {
            return;
        };
        let filter_id = egui::Id::new(("project-activity-role", &self.server, Some(project)));
        let mut filter = if page == Page::ProjectActivity {
            ui.ctx()
                .data(|data| data.get_temp::<Page>(filter_id))
                .unwrap_or(page)
        } else {
            page
        };
        let previous_filter = filter;
        let indexed = s
            .server_capabilities
            .iter()
            .any(|c| c == factory_protocol::desktop_reads::CAPABILITY);
        let totals_scope = self
            .desktop_window
            .as_ref()
            .map(|(query, ..)| query)
            .filter(|query| {
                query.view == "sessions"
                    && query.project == Some(project)
                    && query.role == session_query_role(filter)
                    && query.q == self.query
            });
        let totals = totals_scope.and(match page {
            Page::ProjectActivity => self.activity_counts,
            Page::Sessions => self.direct_counts,
            _ => None,
        });
        let loaded_bucket = totals_scope
            .filter(|_| page == Page::ProjectActivity && totals.is_some())
            .map(|query| query.closed);
        let mut sessions = sessions_for_page(&s, project, filter);
        let mut manual: Vec<_> = s
            .directs
            .iter()
            .filter(|d| page == Page::Sessions && d.project_id == project && !d.release_agent)
            .collect();
        let manual_archived = |d: &factory_protocol::directs::Direct| {
            d.state == factory_protocol::directs::DirectState::Archived
        };
        let mut awaiting_review = Vec::new();
        {
            let now = crate::overview::now_ms();
            let archived = |c: &RunnerCommand| {
                session_archived_for_page(
                    &s,
                    c,
                    page,
                    now,
                    &self.settings.archived_orchestrator_failures,
                )
            };
            if page == Page::Reviewer {
                awaiting_review.extend(s.tickets.iter().filter(|t| {
                    t.project_id == project
                        && t.status.lifecycle() == TicketState::Validating
                        && !sessions.iter().any(|c| {
                            !archived(c)
                                && c.agent_spec
                                    .as_ref()
                                    .is_some_and(|a| a.review_of == Some(t.id))
                        })
                }));
                awaiting_review.sort_by_key(|t| (t.updated_unix_ms, t.id));
            }
            let mut failures = Vec::new();
            let mut next_archive = None;
            let mut closed = 0;
            for c in &sessions {
                if archived(c) {
                    closed += 1;
                } else if c.state == CommandState::Failed
                    && (page == Page::Orchestrator
                        || page == Page::Sessions && session_role_page(c) == Page::Orchestrator)
                {
                    if page == Page::Orchestrator {
                        failures.push(c.id);
                    }
                    let deadline = orchestrator_failure_archive_at(&s, c);
                    next_archive =
                        Some(next_archive.map_or(deadline, |next: u64| next.min(deadline)));
                }
            }
            if let Some(deadline) = next_archive {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(
                        deadline.saturating_sub(now),
                    ));
            }
            let mut selected = usize::from(self.sessions_closed);
            let (active_count, archive_count) =
                if page == Page::Sessions || indexed && page == Page::ProjectActivity {
                    (
                        totals.map(|counts| counts.active),
                        totals.map(|counts| counts.archive),
                    )
                } else {
                    (
                        Some(sessions.len() - closed + awaiting_review.len()),
                        Some(closed),
                    )
                };
            let archive_all = design::section_toolbar_action(
                ui,
                match page {
                    Page::Supervisor => "supervisor",
                    Page::Reviewer => "reviewer",
                    Page::Orchestrator => "controller",
                    Page::Memorizer => "memorizer",
                    Page::Merger => "merger",
                    Page::ProjectActivity => "project-activity",
                    _ => "session",
                },
                &mut self.query,
                if page == Page::Sessions {
                    crate::tr!("Chats durchsuchen...")
                } else {
                    crate::tr!("Sessions durchsuchen …")
                },
                &[
                    (
                        if matches!(
                            page,
                            Page::ProjectActivity
                                | Page::Orchestrator
                                | Page::Supervisor
                                | Page::Memorizer
                        ) {
                            crate::tr!("Aktiv")
                        } else {
                            crate::tr!("Offen")
                        },
                        active_count,
                    ),
                    (
                        if page == Page::Sessions {
                            crate::tr!("Archiviert")
                        } else if matches!(
                            page,
                            Page::ProjectActivity
                                | Page::Orchestrator
                                | Page::Supervisor
                                | Page::Memorizer
                        ) {
                            crate::tr!("Verlauf")
                        } else if controllers {
                            crate::tr!("Archiv")
                        } else {
                            crate::tr!("Geschlossen")
                        },
                        archive_count,
                    ),
                ],
                &mut selected,
                |_| {},
                if page == Page::ProjectActivity {
                    design::SECTION_FILTER_WIDTH
                } else {
                    0.0
                },
                |ui| {
                    if page == Page::ProjectActivity {
                        let _filter = design::section_filter(
                            ui,
                            crate::tr!("Nach Rolle filtern"),
                            &mut filter,
                            &[
                                (page, crate::tr!("Alle")),
                                (Page::Orchestrator, "Orchestrator"),
                                (Page::Supervisor, "Supervisor"),
                                (Page::Memorizer, "Memorizer"),
                            ],
                        );
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(
                                egui::Id::new("test-project-activity-filter"),
                                _filter.rect,
                            )
                        });
                    }
                },
                (page == Page::Orchestrator).then(|| {
                    (
                        crate::tr!("Alle Fehlgeschlagenen ins Archiv verschieben"),
                        failures.is_empty().then_some(crate::tr!(
                            "Keine fehlgeschlagenen Läufe zum Archivieren vorhanden."
                        )),
                    )
                }),
            );
            if archive_all {
                self.settings
                    .archived_orchestrator_failures
                    .extend(failures);
                self.settings_dirty = true;
                self.notice(crate::tr!("Fehlgeschlagene Orchestrator-Läufe archiviert."));
                ui.ctx().request_repaint();
            }
            if filter != previous_filter {
                ui.ctx()
                    .data_mut(|data| data.insert_temp(filter_id, filter));
                sessions = sessions_for_page(&s, project, filter);
                ui.ctx().request_repaint();
            }
            self.sessions_closed = selected == 1;
            if indexed
                && self.desktop_window.as_ref().is_none_or(|(query, ..)| {
                    query.view != "sessions"
                        || query.project != Some(project)
                        || query.role != session_query_role(filter)
                        || query.q != self.query
                        || query.closed != self.sessions_closed
                })
            {
                #[cfg(test)]
                ui.ctx()
                    .data_mut(|d| d.insert_temp(egui::Id::new("test-view-loading"), true));
                crate::skeleton::show(ui, crate::skeleton::Kind::Chats);
                return;
            }
            let needle = if indexed {
                String::new()
            } else {
                self.query.to_lowercase()
            };
            awaiting_review.retain(|t| {
                !self.sessions_closed && task_summary(&s, t).to_lowercase().contains(&needle)
            });
            sessions.retain(|c| {
                (if let Some(closed) = loaded_bucket.filter(|_| filter == previous_filter) {
                    closed == self.sessions_closed
                } else {
                    session_archived_for_page(
                        &s,
                        c,
                        page,
                        now,
                        &self.settings.archived_orchestrator_failures,
                    ) == self.sessions_closed
                }) && (needle.is_empty()
                    || session_title(&s, c).to_lowercase().contains(&needle)
                    || (matches!(page, Page::Sessions | Page::ProjectActivity)
                        && intent_run_role(c).to_lowercase().contains(&needle))
                    || merger_ticket(&s, c).is_some_and(|t| t.key.to_lowercase().contains(&needle))
                    || c.session_id().to_lowercase().contains(&needle)
                    || c.runner_id.to_string().contains(&needle)
                    || s.runners
                        .iter()
                        .find(|r| r.id == c.runner_id)
                        .is_some_and(|r| r.name.to_lowercase().contains(&needle))
                    || c.agent_progress
                        .as_ref()
                        .is_some_and(|p| p.summary.to_lowercase().contains(&needle)))
            });
            manual.retain(|d| {
                manual_archived(d) == self.sessions_closed
                    && (needle.is_empty()
                        || crate::directs::title(&s, d)
                            .to_lowercase()
                            .contains(&needle)
                        || d.selection.as_ref().is_some_and(|selection| {
                            s.runners.iter().any(|r| {
                                r.id == selection.runner_id
                                    && r.name.to_lowercase().contains(&needle)
                            })
                        }))
            });
        }
        if sessions.is_empty() && awaiting_review.is_empty() && manual.is_empty() {
            let message = if page == Page::ProjectActivity {
                crate::tr!("Keine passende Projektaktivität").into()
            } else if controllers {
                let modifier = if self.query.is_empty() {
                    ""
                } else {
                    crate::tr!("passenden ")
                };
                crate::tr!(
                    "Keine {modifier}{}-Läufe",
                    page.title(),
                    modifier = modifier
                )
            } else if !self.query.is_empty() {
                crate::tr!("Keine passenden Sessions").into()
            } else if self.sessions_closed {
                crate::tr!("Keine geschlossenen Sessions").into()
            } else {
                crate::tr!("Keine Sessions").into()
            };
            design::list_empty_state(ui, page.icon(), &message);
            return;
        }
        enum Row<'a> {
            Work(&'a RunnerCommand),
            Manual(&'a factory_protocol::directs::Direct),
        }
        let session_index = SessionListIndex::new(&s);
        let mut rows: Vec<_> = sessions
            .iter()
            .map(Row::Work)
            .chain(manual.into_iter().map(Row::Manual))
            .collect();
        if s.server_capabilities
            .iter()
            .any(|c| c == factory_protocol::desktop_reads::SCROLL_CAPABILITY)
        {
            rows.sort_by_key(|row| {
                std::cmp::Reverse(match row {
                    Row::Work(c) => (c.created_unix_ms, c.id),
                    Row::Manual(d) => (d.created_unix_ms, d.id),
                })
            });
        } else if page == Page::Sessions {
            rows.sort_by_cached_key(|row| {
                std::cmp::Reverse(match row {
                    Row::Work(c) => session_index.activity(c),
                    Row::Manual(d) => session_index.direct_activity(d),
                })
            });
        }
        let layout_id = ui.make_persistent_id((
            "session-list-layout",
            &self.server,
            project,
            page,
            self.sessions_closed,
        ));
        let layout = ui.data_mut(|data| {
            data.get_temp_mut_or_default::<std::sync::Arc<std::sync::Mutex<SessionListLayout>>>(
                layout_id,
            )
            .clone()
        });
        let mut layout = layout.lock().unwrap_or_else(|error| error.into_inner());
        let row_ids: Vec<_> = rows
            .iter()
            .map(|row| match row {
                Row::Work(command) => command.session_root(),
                Row::Manual(direct) => direct.id,
            })
            .collect();
        let mut scroll = crate::list_scroll::Scroll::prepare(
            ui,
            self.desktop_scroll_scope(),
            row_ids.iter().map(ToString::to_string).collect(),
        );
        if layout.rows != row_ids {
            layout.rows = row_ids;
            layout.list.reset();
        }
        layout.list.hide_on_resize(None);
        if scroll.inserted > 0 {
            layout.list.items_inserted_at_start(scroll.inserted);
        }
        let mut area = egui::ScrollArea::vertical()
            .id_salt(("sessions", project, page, self.sessions_closed))
            .animated(false);
        if let Some(offset) = scroll.offset {
            area = area.vertical_scroll_offset(offset);
        }
        let output=area.show(ui, |ui| {
                for ticket in awaiting_review {
                    design::task_row_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let title = task_summary(&s, ticket);
                            let width = (ui.available_width() - 220.0).max(1.0);
                            let job = design::elided_text_job(title.clone(), egui::FontId::proportional(18.0), ui.visuals().text_color(), width, 1);
                            ui.add(egui::Label::new(job)).on_hover_text(title);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button(crate::tr!("Intent anzeigen")).clicked() {
                                    self.navigate(Target::Task(project, ticket.id));
                                }
                                let status = crate::tr!("Wartend");
                                 design::runner_badge(ui, status.into(), pill_status_color(status), self.online,
                                     crate::runner_status::Offline::intent(&s, ticket));
                            });
                        });
                    });
                }
                  let visible_rows = layout.list.ui_custom_layout(ui, rows.len(), |ui, row| {
                      let start=ui.next_widget_position().y;
                      let c = match &rows[row] {
                          Row::Work(c) => c,
                          Row::Manual(d) => {
                                self.direct_list_card(ui, &s, d, &session_index);
                               scroll.record(&d.id.to_string(),start,ui.next_widget_position().y-start);
                              return 1;
                         }
                     };
                     ui.push_id(c.session_root(), |ui| {
                         if page == Page::ProjectActivity {
                             self.project_activity_card(ui, &s, project, c, &session_index);
                             return;
                         }
                         let offline = if self.sessions_closed { Default::default() }
                             else if let Some(t) = session_index.last_task(c) { crate::runner_status::Offline::intent(&s, t) }
                             else { crate::runner_status::Offline::assigned(&s, runner_offline_for_command(&s, c).then_some(c.runner_id)) };
                         let _row=design::task_row_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y=4.0;
                            ui.horizontal_top(|ui| {
                                let (status, color) = session_list_pill(&s, page, &c, session_index.last_task(c));
                                let color = if self.sessions_closed && page == Page::Sessions { MUTED } else { color };
                                 let role = (page == Page::Sessions).then(|| intent_run_role(c));
                                  let badges_width=design::badge_width(ui,status)
                                     + role.map_or(0.0, |role| design::badge_width(ui, role) + ui.spacing().item_spacing.x);
                                let width=(ui.available_width()-badges_width.max(185.0)).max(1.0);
                                ui.allocate_ui_with_layout(egui::vec2(width,0.0),egui::Layout::top_down(egui::Align::LEFT),|ui| {
                                     let title=session_title(&s,&c);
                                     let kind = match c.agent_spec.as_ref().map(|spec| spec.role.as_str()) {
                                         Some("memorizer" | "orchestrator-memory") => design::ListEntryKind::Memorizer,
                                         Some("supervisor") => design::ListEntryKind::Supervisor,
                                         _ => design::ListEntryKind::Session,
                                     };
                                     let _title = design::ticket_title(ui, kind, "", &title,
                                          egui::FontId::proportional(design::LIST_CARD_TITLE_SIZE), width).on_hover_text(title);
                                    #[cfg(test)]
                                    ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("test-session-row-title",c.session_root())),_title.rect));
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min),|ui| {
                                     ui.scope(|ui|design::runner_badge(ui,status.into(),color,self.online,offline)).response.on_hover_text(session_status(&s,&c));
                                      if let Some(role) = role {
                                          badge(ui, role, MUTED);
                                      }
                                });
                             });
                             design::card_token_line(ui, s.token_totals.by_session.get(&c.session_root()).copied());
                             ui.horizontal_top(|ui| {
                                let metadata_width=(ui.available_width()-290.0).max(100.0);
                                let metadata=ui.allocate_ui_with_layout(egui::vec2(metadata_width,0.0),egui::Layout::top_down(egui::Align::LEFT),|ui| {
                                    ui.spacing_mut().item_spacing.y=design::TASK_METADATA_LINE_GAP;
                                     if let Some(CommandOutput::WorkspaceError { workspace_error }) = &c.result {
                                         ui.add(egui::Label::new(egui::RichText::new(workspace_error).color(RED)).wrap());
                                      } else {
                                          let ticket = session_index.last_task(c);
                                         let task = ticket.map(|t| task_summary(&s, t)).unwrap_or_else(||crate::tr!("Keine zugeordnete Aufgabe").into());
                                         let label = ui.add(egui::Label::new(egui::RichText::new(crate::tr!("Letzte Aufgabe: {task}", task = task)).color(MUTED)).wrap());
                                         if let Some(ticket) = ticket {
                                             label.on_hover_text(task_preview_source(&s, ticket));
                                         }
                                    }
                                     if let Some(name) = offline.name() { ui.colored_label(MUTED, name); }
                                     let _activity=ui.colored_label(MUTED,crate::tr!("Zuletzt aktiv {}", timestamp(session_index.activity(c)))).on_hover_text(crate::tr!("Letzte bekannte Änderung an Ausführung, Fragen oder zugeordneter Aufgabe; kein Verbindungs-Heartbeat."));
                                    #[cfg(test)]
                                    ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("test-session-row-activity",c.session_root())),_activity.rect));
                                }).response;
                                if c.kind == CommandKind::PrepareWorkspace {
                                    return;
                                }
                                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(),metadata.rect.height()),egui::Layout::right_to_left(egui::Align::Max),|ui| {
                                    let open=ui.button(crate::tr!("OpenCode anzeigen"));
                                    #[cfg(test)]
                                    ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("test-session-row-open",c.session_root())),open.rect));
                                    if open.clicked() {self.open_session(project,c.session_root());}
                                    if s.questions.iter().any(|q| q.session_id == c.session_id() && needs_answer(q)) {
                                        let questions = design::button(ui, egui::Button::new(crate::tr!("Zu den Fragen")), design::offline(self.online));
                                        #[cfg(test)]
                                        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-session-row-questions", c.session_root())), questions.rect));
                                        if questions.clicked() {
                                            self.navigate(Target::Questions(project, c.session_id()));
                                        }
                                     } else if page == Page::Sessions && session_role_page(c) == Page::Sessions
                                         && c.state == CommandState::Succeeded
                                        && !command_publication_blocked(c) && !session_closed(&s, c)
                                        && s.commands.iter().rev().find(|other| other.stream_id == c.stream_id
                                            && other.kind == CommandKind::RunAgent).is_some_and(|last| last.id == c.id)
                                        && !s.commands.iter().any(|other| other.stream_id == c.stream_id
                                            && matches!(other.state, CommandState::Pending | CommandState::Accepted))
                                    {
                                        if let Some(stream) = s.streams.iter().find(|w| w.id == c.stream_id) {
                                            let close = design::button(ui, egui::Button::new(crate::tr!("Session schließen")), design::offline(self.online));
                                            #[cfg(test)]
                                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(("test-session-row-close", c.session_root())), close.rect));
                                            if close.clicked() {
                                                self.confirm_close_session(c, stream);
                                            }
                                        }
                                    }
                                });
                            });
                        });
                        #[cfg(test)]
                         ui.ctx().data_mut(|d|d.insert_temp(egui::Id::new(("test-session-row",c.session_root())),_row.response.rect));
                     });
                      scroll.record(&c.session_root().to_string(),start,ui.next_widget_position().y-start);
                      1
              });
                  if visible_rows.item_range.end==rows.len() && self.backend.loading_more_desktop_rows() {
                      crate::skeleton::tail(ui, crate::skeleton::Kind::Chats);
                  }
                  #[cfg(test)]
                 ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-session-list-range"), visible_rows.item_range));
                 #[cfg(not(test))]
                  let _ = visible_rows;
              });
        let edge = scroll.finish(ui, &output);
        self.load_scroll_edge(edge);
    }

    pub(super) fn project_activity_card(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        project: ProjectId,
        command: &RunnerCommand,
        index: &SessionListIndex<'_>,
    ) {
        let root = command.session_root();
        let (status, color) = project_activity_pill(command);
        let offline = crate::runner_status::Offline::assigned(
            s,
            runner_offline_for_command(s, command).then_some(command.runner_id),
        );
        let can_open = command.kind != CommandKind::PrepareWorkspace;
        let has_questions = can_open
            && s.questions
                .iter()
                .any(|q| q.session_id == command.session_id() && needs_answer(q));
        let card = design::intent_list_card(
            ui,
            offline.color(color).gamma_multiply(0.8),
            can_open,
            |ui| {
                let (_title, _) = design::intent_list_header(
                    ui,
                    "",
                    &session_title(s, command),
                    has_questions.then_some(design::FLOW_PILL_ACTION_SIZE.x),
                    |ui, width| {
                        design::IntentCardPill::status(ui, "", status, color, None, width)
                            .with_runner(offline)
                    },
                    |ui| {
                        let questions = design::intent_card_pill_action(
                            ui,
                            egui_phosphor::regular::QUESTION,
                            crate::tr!("Zu den Fragen"),
                            design::offline(self.online),
                        );
                        if questions.clicked() {
                            self.navigate(Target::Questions(project, command.session_id()));
                        }
                    },
                );
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new(("test-session-row-title", root)), _title.rect)
                });
                if let Some(CommandOutput::WorkspaceError { workspace_error }) = &command.result {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(workspace_error)
                                .size(design::CARD_TEXT_SIZE)
                                .color(RED),
                        )
                        .wrap(),
                    );
                } else if let Some(progress) = &command.agent_progress {
                    design::intent_list_preview(ui, &progress.summary, 3);
                }
                design::card_token_line(ui, s.token_totals.by_session.get(&root).copied());
                design::intent_list_metadata(ui, offline.metadata(format!("{} · {}", intent_run_role(command),
                crate::tr!("Zuletzt aktiv {}", timestamp(index.activity(command))))))
                .on_hover_text(crate::tr!("Letzte bekannte Änderung an Ausführung, Fragen oder zugeordneter Aufgabe; kein Verbindungs-Heartbeat."));
            },
        );
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new(("test-session-row", root)), card.rect));
        if card.clicked() {
            self.open_session(project, root);
        }
    }

    pub(super) fn direct_list_card(
        &mut self,
        ui: &mut egui::Ui,
        s: &Snapshot,
        direct: &factory_protocol::directs::Direct,
        session_index: &SessionListIndex<'_>,
    ) {
        ui.push_id(("manual-session", direct.id), |ui| {
            let index = self
                .tabs
                .iter()
                .position(|tab| tab.direct_id == Some(direct.id));
            let status = self.direct_current_activity(s, direct, index);
            let offline = crate::runner_status::Offline::direct(s, direct, &status);
            let (label, color) = (status.label.as_deref().unwrap_or_default(), status.color);
            let shown = offline.label(label);
            let reference = direct.reference.as_deref().unwrap_or_default();
            let card = design::intent_list_card(
                ui,
                offline.color(color).gamma_multiply(0.8),
                true,
                |ui| {
                    let (_title, _) = design::intent_list_header(
                        ui,
                        reference,
                        crate::directs::card_title(s, direct),
                        None,
                        |ui, width| {
                            design::IntentCardPill::status(ui, "", &shown, color, None, width)
                                .with_runner(offline)
                        },
                        |_| {},
                    );
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(
                            egui::Id::new(("test-manual-session-title", direct.id)),
                            _title.rect,
                        )
                    });
                    if let Some(explanation) = design::card_explanation(&shown, label) {
                        ui.label(
                            egui::RichText::new(explanation)
                                .size(design::LIST_CARD_DETAIL_SIZE)
                                .color(offline.color(color)),
                        );
                    }
                    design::card_token_line(
                        ui,
                        direct
                            .root_command_id
                            .and_then(|id| s.token_totals.by_session.get(&id).copied()),
                    );
                    let command = direct
                        .current_command_id
                        .and_then(|id| session_index.command(id));
                    self.card_cli_preview(
                        ui,
                        s,
                        command,
                        &[],
                        self.settings.hide_chat_session_activity,
                    );
                    let metadata = self.card_runner_model(s, command, direct.project_id);
                    design::intent_list_metadata(
                        ui,
                        if shown == label {
                            offline.metadata(metadata)
                        } else {
                            metadata
                        },
                    )
                    .on_hover_text(crate::tr!(
                        "Zuletzt aktiv {}",
                        timestamp(session_index.direct_activity(direct))
                    ));
                },
            );
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    egui::Id::new(("test-manual-session-card", direct.id)),
                    card.rect,
                )
            });
            if card.clicked() {
                self.open_direct(direct);
            }
        });
    }
}
