use super::*;

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui, index: usize) {
    let Some(snapshot) = app.snapshot.clone() else {
        return;
    };
    let id = app.tabs[index].intent.unwrap();
    let Some(ticket) = app.ticket_for_view(&snapshot, id).cloned() else {
        if app.intent_context_errors.contains_key(&id) {
            crate::intent_details_view::context_read(ui, app, id);
        } else {
            crate::skeleton::show(ui, crate::skeleton::Kind::Conversation);
        }
        return;
    };
    let mut state = std::mem::take(&mut app.tabs[index].intent_history);
    state.input_read.settle(app);
    state.event_read.settle(app);
    state.payload.settle(app);
    if let Some(page) = state.input_read.value.take() {
        state.inputs_loaded = true;
        state.input_pages.observe(
            state.input_before.take(),
            page.next_before,
            page.entries.iter().map(|i| i.sequence),
        );
        state.next_input = state.input_pages.next();
        if initial_load::merge_page(
            &mut state.inputs,
            page.entries.into_iter().map(|v| (v.sequence, v)),
        ) {
            state.revision += 1;
        }
    }
    if let Some(page) = state.event_read.value.take() {
        state.events_loaded = true;
        state.event_pages.observe(
            state.event_before.take(),
            page.next_before,
            page.entries.iter().map(|i| i.sequence),
        );
        state.next_event = state.event_pages.next();
        if initial_load::merge_page(
            &mut state.events,
            page.entries.into_iter().map(|v| (v.sequence, v)),
        ) {
            state.revision += 1;
        }
    }
    if app.online {
        if let Some(before) = state
            .next_input
            .filter(|_| !state.input_read.is_pending() && state.input_read.error.is_none())
        {
            state.input_before = Some(before);
            state
                .input_read
                .fetch(app, &format!("/v1/tasks/{id}/inputs?before={before}"));
        }
        if let Some(before) = state
            .next_event
            .filter(|_| !state.event_read.is_pending() && state.event_read.error.is_none())
        {
            state.event_before = Some(before);
            state
                .event_read
                .fetch(app, &format!("/v1/tasks/{id}/history?before={before}"));
        }
    }
    if app.online
        && app.indexed_contexts.contains(&id)
        && state.next_input.is_none()
        && state.next_event.is_none()
        && !state.facts_current
        && !state.input_read.is_pending()
        && !state.event_read.is_pending()
    {
        state.facts_current = true;
        if !state.input_read.is_pending() {
            state.input_before = None;
            state
                .input_read
                .fetch(app, &format!("/v1/tasks/{id}/inputs"));
        }
        if !state.event_read.is_pending() {
            state.event_before = None;
            state
                .event_read
                .fetch(app, &format!("/v1/tasks/{id}/history"));
        }
        if state
            .payload
            .value
            .as_ref()
            .is_none_or(|p| p.revision.0 < ticket.revision.0)
            && !state.payload.is_pending()
        {
            state.payload.fetch(app, &format!("/v1/tasks/{id}"));
        }
    }
    for c in app.tabs[index].phase_commands.values() {
        state.commands.insert(c.id, c.clone());
    }
    if !state.presented {
        crate::intent_details_view::load_settings(app, index, &ticket);
    }
    if !state.presented && !initial_load::ready(app, index, &state) {
        state.prepared_layout = None;
        initial_load::show_loading(ui, app, index, &mut state);
        app.tabs[index].intent_history = state;
        return;
    }
    let preparing = !state.presented;
    let loading_rect = ui.available_rect_before_wrap();
    if preparing {
        crate::skeleton::paint(ui, loading_rect, crate::skeleton::Kind::Conversation);
    }
    let mut body = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("intent-ready")
            .max_rect(loading_rect),
    );
    if preparing {
        body.set_invisible();
    }
    let ui = &mut body;
    let mut commands = state.commands.values().cloned().collect::<Vec<_>>();
    if !commands.is_empty() {
        app.tabs[index].awaiting_session = false;
    }
    commands.sort_by_key(|c| (c.created_unix_ms, c.id));
    let mode = factory_protocol::intent_history::composer_mode(ticket.status);
    let stable = CommandId(id.0);
    let questions = snapshot
        .questions
        .iter()
        .filter(|q| question_blocks_prompt(q))
        .filter(|q| {
            commands
                .iter()
                .any(|c| c.id == q.command_id && q.session_id == c.session_id())
                || intent_clarification(q, &ticket)
        })
        .map(|q| {
            app.tabs[index]
                .question_details
                .get(&q.id)
                .filter(|full| full.update_seq == q.update_seq && full.state == q.state)
                .unwrap_or(q)
                .clone()
        })
        .collect::<Vec<_>>();
    let question = question_for_composer(questions.iter().filter(|q| {
        question_metadata_only(q) || crate::dialogs::session_question_fields(q).is_some()
    }));
    for q in questions.iter().filter(|q| question_metadata_only(q)) {
        app.load_question_details_for_tab(index, q, false);
    }
    let blocked = design::offline(app.online)
        .or((mode == ComposerMode::Locked).then_some(crate::tr!(
            "Senden ist während Review und Integration gesperrt."
        )))
        .or((mode == ComposerMode::Answer && question.is_none())
            .then_some(crate::tr!("Antwort benötigt")));
    let panel = design::session_prompt_panel(egui::Id::new(("intent-composer", id))).show_inside(
        ui,
        |ui| {
            let current = crate::tab_activity::current_run(&snapshot, &ticket).or_else(|| {
                ticket.execution_command.and_then(|id| {
                    snapshot
                        .commands
                        .iter()
                        .find(|c| c.id == id)
                        .or_else(|| state.commands.get(&id))
                })
            });
            let mut footer = crate::dialogs::SessionPromptFooter::default();
            footer.navigation_root = app.navigation_command(index);
            footer.details = app.session_execution_details(current, None, ticket.project_id);
            footer.status = Some(
                current
                    .filter(|c| !review_snapshot_retry_pending(c))
                    .map(|c| {
                        (
                            session_status(&snapshot, c).into(),
                            crate::views::pill_status_color(session_status(&snapshot, c)),
                        )
                    })
                    .unwrap_or_else(|| {
                        (
                            task_display_status(&snapshot, &ticket).into(),
                            crate::views::intent_wait_color(
                                ticket.status,
                                ticket.state_changed_unix_ms,
                            ),
                        )
                    }),
            );
            if let Some(command) = current.filter(|c| {
                c.state == CommandState::Accepted
                    && !app.session_prompt_pending(index)
                    && app.session_turn_has_ended(index, c, true)
                    && c.agent_progress
                        .as_ref()
                        .is_none_or(|p| p.phase != AgentPhase::Finalizing)
                    && !snapshot
                        .questions
                        .iter()
                        .any(|q| q.command_id == c.id && question_blocks_prompt(q))
            }) {
                use factory_protocol::desktop_reads::TabSessionStatus;
                let outcome = app.tabs[index]
                    .archives
                    .get(&command.id)
                    .and_then(|entries| {
                        conversation::current_turn_outcome(
                            entries,
                            Some(&app.tabs[index].message_positions),
                        )
                    });
                let status = crate::tab_activity::session_status(
                    match outcome {
                        Some("failed" | "error") => TabSessionStatus::Failed,
                        Some("interrupted") => TabSessionStatus::Paused,
                        _ => TabSessionStatus::Done,
                    },
                    app.online,
                );
                footer.status = status.label.map(|label| (label, status.color));
            }
            if app.session_prompt_transferring(index) {
                footer.status = Some((
                    crate::tr!("Nachricht wird übertragen …").into(),
                    crate::app::BLUE,
                ));
            }
            crate::runner_status::Offline::intent(&snapshot, &ticket).footer(&mut footer);
            if let Some(q) = question {
                if question_metadata_only(q) {
                    if app.tabs[index].question_details_failed {
                        ui.colored_label(
                            RED,
                            crate::tr!(
                                "Frage konnte nicht geladen werden. Bitte erneut versuchen."
                            ),
                        );
                        let retry = design::button(
                            ui,
                            egui::Button::new(crate::tr!("Erneut versuchen")),
                            design::offline(app.online),
                        );
                        #[cfg(test)]
                        ui.data_mut(|d| {
                            d.insert_temp(
                                egui::Id::new(("test-intent-question-retry", q.id)),
                                retry.rect,
                            )
                        });
                        if retry.clicked() {
                            app.load_question_details_for_tab(index, q, true);
                        }
                    } else {
                        ui.spinner();
                    }
                } else {
                    let root = commands
                        .iter()
                        .find(|c| c.id == q.command_id)
                        .map_or(stable, RunnerCommand::session_root);
                    crate::dialogs::session_question_prompt(ui, app, root, q, &mut footer);
                }
            } else if !questions.is_empty() {
                // Metadata loading and generic forms use their transcript controls.
                // Never replace a pending form with a normal prompt or a second editor.
            } else {
                let mut composer = app.session_prompts.remove(&stable).unwrap_or_else(|| {
                    crate::dialogs::TaskDialog::intent_session(app, ticket.project_id, id)
                });
                composer.show_session_prompt(ui, app, blocked, &mut footer);
                app.session_prompts.insert(stable, composer);
            }
            footer.ensure_visible(ui);
            let active = app.online
                && app.session_working_for(
                    index,
                    snapshot.questions.iter().filter(|q| {
                        question_blocks_prompt(q) && current.is_some_and(|c| q.command_id == c.id)
                    }),
                    current,
                );
            #[cfg(test)]
            ui.data_mut(|d| d.insert_temp(egui::Id::new("test-intent-footer-active"), active));
            footer.paint(active);
        },
    );
    #[cfg(test)]
    ui.data_mut(|d| {
        d.insert_temp(
            egui::Id::new("test-intent-composer-panel"),
            panel.response.rect,
        )
    });
    let _ = panel;
    let submitted = app.submitted_session_prompts(index);
    let tab = &app.tabs[index];
    let archives = tab
        .archives
        .iter()
        .filter(|(cmd, _)| state.commands.contains_key(cmd))
        .flat_map(|(cmd, values)| values.iter().map(move |v| (*cmd, v.clone())))
        .collect::<Vec<_>>();
    let sources = state.commands.keys().copied().collect();
    let prepared = state.transcript_cache.prepare(
        Some(&snapshot),
        archives.clone(),
        &tab.message_positions,
        &tab.question_details,
        (tab.root, None, Some(id), false),
        || {
            let mut entries = conversation::ordered_messages(
                archives.into_iter(),
                false,
                Some(&tab.message_positions),
            );
            order_runs(&state.commands, &mut entries);
            conversation::fold_turn_outcomes(&mut entries);
            conversation::transcript_rows_for_sources(
                entries,
                Some(&snapshot),
                tab.root,
                None,
                &tab.question_details,
                Some(&sources),
            )
        },
    );
    let native_positions = prepared
        .iter()
        .enumerate()
        .filter_map(|(n, row)| {
            let conversation::TranscriptRow::Message(cmd, m) = row else {
                return None;
            };
            Some((m.message["id"].as_str()?.to_owned(), (*cmd, n as u64)))
        })
        .collect::<BTreeMap<_, _>>();
    let oldest = commands
        .iter()
        .filter(|c| tab.initialized.contains(&c.id))
        .map(|c| c.created_unix_ms)
        .min()
        .unwrap_or(u64::MAX);
    let mut rows = Vec::new();
    if let Some(payload) = &state.payload.value {
        rows.push(Row::Order(payload.clone()));
    }
    rows.push(Row::Settings(ticket.clone()));
    let event_start = if commands.is_empty()
        || (app.intent_context_next.get(&id).is_none() && tab.older_archive(&snapshot).is_none())
    {
        0
    } else {
        oldest
    };
    let visible_events = state
        .events
        .values()
        .filter(|e| e.created_unix_ms >= event_start);
    // Archive identity/position is authoritative within a native execution.
    // Only the execution envelopes and Factory events are ordered by time.
    for c in &commands {
        // A role boundary belongs to execution metadata, not to the archive
        // window. Older status events must retain their section before its
        // native messages have been opened.
        rows.push(Row::Section(c.clone(), 0));
        if c.kind != CommandKind::RunAgent {
            if let Some(result) = tab
                .execution_details
                .get(&c.id)
                .and_then(|c| c.result.clone())
                .or_else(|| c.result.clone())
            {
                if factory_protocol::intent_history::workspace_error_shown(
                    visible_events.clone(),
                    c.id,
                    &result,
                ) {
                    continue;
                }
                let at = factory_protocol::intent_history::completion_time(
                    state.events.values(),
                    c.id,
                    c.state,
                )
                .or_else(|| {
                    commands
                        .iter()
                        .skip_while(|next| next.id != c.id)
                        .nth(1)
                        .map(|next| next.created_unix_ms)
                })
                .unwrap_or(u64::MAX);
                rows.push(Row::Result(c.id, result, at));
            }
        }
    }
    // Add complete Factory facts, not another native-session projection.
    for e in visible_events {
        let mut event = e.clone();
        event.message = sections::event_message(e, &state.commands);
        rows.push(Row::Event(event));
    }
    for input in state.inputs.values() {
        let show_body = !native_positions.contains_key(
            &factory_protocol::queued_prompt_message_id(input.request_id),
        );
        rows.push(Row::Input(input.clone(), show_body));
    }
    for (request, (prompt, color)) in submitted {
        if prompt.native_message_id.as_ref().is_some_and(|message| {
            native_positions.contains_key(message)
                || state.inputs.values().any(|input| {
                    factory_protocol::queued_prompt_message_id(input.request_id) == *message
                })
        }) {
            continue;
        }
        rows.push(Row::Pending(request, prompt, color));
    }
    let mut native = prepared.as_ref().clone();
    // Open questions use the shared controls below the history, not a second
    // inline editor at their archived position. Keep the native tool call.
    native.retain(|row|!matches!(row,conversation::TranscriptRow::Question(q)
        if questions.iter().any(|open|open.id==q.id) || state.commands.get(&q.command_id).is_some_and(|c|q.session_id!=c.session_id())));
    let rows = merge_rows(native, rows);
    let native = rows
        .iter()
        .filter_map(|row| {
            if let Row::Native(row) = row {
                Some(row.clone())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    // Archive identity anchors the reader; revisions invalidate measured row
    // heights independently. A streaming revision must not create a new row.
    let native_revision = egui::util::hash(
        &native
            .iter()
            .map(|row| match row {
                conversation::TranscriptRow::Message(_, message) => {
                    (0, message.sequence, message.sample_revision)
                }
                conversation::TranscriptRow::Question(question) => (1, question.update_seq.0, 0),
                conversation::TranscriptRow::Factory(_) => (2, 0, 0),
            })
            .collect::<Vec<_>>(),
    );
    let rows = document_rows(&rows, &native, &snapshot);
    let jump_to_end = std::mem::take(&mut app.tabs[index].scroll_to_end);
    if jump_to_end {
        state.jump = None;
        state.anchor = None;
        app.tabs[index].follow = true;
    }
    let follow = (preparing || app.tabs[index].follow) && state.jump.is_none();
    let history_changed = app.tabs[index].history_prepended;
    app.tabs[index].history_prepended = false;
    let layout = rows.iter().map(DocumentRow::key).collect::<Vec<_>>();
    let passive = ui.input(|i| {
        i.smooth_scroll_delta == egui::Vec2::ZERO
            && i.raw_scroll_delta == egui::Vec2::ZERO
            && !i.pointer.any_down()
    });
    let prior = if !follow
        && passive
        && (history_changed
            || layout != state.layout
            || state.revision != state.observed_revision
            || native_revision != state.native_revision)
    {
        state.anchor
    } else {
        None
    };
    state.layout = layout;
    state.observed_revision = state.revision;
    state.native_revision = native_revision;
    let target = state
        .jump
        .filter(|id| {
            state.commands.get(id).is_some_and(|c| {
                c.kind != CommandKind::RunAgent || app.tabs[index].initialized.contains(id)
            })
        })
        .map(|c| egui::Id::new(("intent-section", c)));
    let mut next_anchor = None;
    let mut jumped = false;
    let mut measured_to_end = false;
    let list_key = format!("intent-history/{id}");
    let mut list = app.take_list(
        &list_key,
        egui::util::hash(&(&state.layout, state.revision, state.native_revision)),
    );
    let selection_id = ui.make_persistent_id(("intent-selection", id));
    let mut selection = conversation::TranscriptSelection::load(ui, selection_id);
    let mut selection_delta = 0.;
    // Keep virtual row measurements stable when the scrollbar appears.
    let scrollbar = &mut ui.style_mut().spacing.scroll;
    scrollbar.floating = true;
    scrollbar.floating_allocated_width = 0.;
    scrollbar.floating_width = scrollbar.bar_width;
    scrollbar.dormant_handle_opacity = scrollbar.active_handle_opacity;
    let scroll = conversation::transcript_scroll_area()
        .id_salt(("intent-document", id))
        .stick_to_bottom(follow)
        .animated(false)
        .scroll_source(egui::scroll_area::ScrollSource {
            drag: false,
            ..Default::default()
        })
        .show_viewport(ui, |ui, viewport| {
            let visible = viewport.translate(ui.max_rect().min.to_vec2());
            let (retained, delta) = conversation::TranscriptSelection::update(
                &mut selection,
                ui,
                visible,
                viewport.top(),
            );
            selection_delta = delta;
            conversation::transcript_surface(ui, visible, retained, |ui| {
                crate::intent_details_view::problems(ui, app, &snapshot, &ticket);
                for loading in [
                    state.payload.value.is_none() && state.payload.is_pending(),
                    !state.inputs_loaded && state.input_read.is_pending(),
                    !state.events_loaded && state.event_read.is_pending(),
                ] {
                    if loading {
                        crate::skeleton::tail(ui, crate::skeleton::Kind::History);
                    }
                }
                for (part, error) in [
                    state.input_read.error.clone(),
                    state.event_read.error.clone(),
                    state.payload.error.clone(),
                ]
                .into_iter()
                .enumerate()
                .filter_map(|(part, error)| error.map(|error| (part, error)))
                {
                    ui.push_id(("intent-read-error", part), |ui| {
                        conversation::factory_error(ui, &error);
                        if design::button(
                            ui,
                            egui::Button::new(crate::tr!("Erneut versuchen")),
                            design::offline(app.online),
                        )
                        .clicked()
                        {
                            state.retry_read(app, id, part);
                        }
                    });
                }
                for (command, error) in app.tabs[index].archive_errors.clone() {
                    ui.push_id(("intent-archive-error", command), |ui| {
                        archive_error(ui, app, index, command, &error, |tab| {
                            tab.cursors
                                .get(&command)
                                .copied()
                                .map_or(ArchiveRead::Latest, ArchiveRead::Newer)
                        });
                    });
                }
                let restoration = prior.or_else(|| target.map(|key| (key, 0.)));
                if let Some((key, y)) = restoration {
                    if let Some(position) = rows.iter().position(|row| row.contains_anchor(key)) {
                        let start = ui.next_widget_position().y;
                        let mut measure =
                            ui.new_child(egui::UiBuilder::new().id_salt("intent-measure"));
                        measure.set_invisible();
                        let origin = measure.next_widget_position().y;
                        for row in &rows[..position] {
                            row.show(&mut measure, app, index);
                        }
                        let mut anchor_top = start + measure.next_widget_position().y - origin;
                        if let DocumentRow::Native(row) = &rows[position] {
                            if row.anchor_key(false) != key {
                                rows[position].show(&mut measure, app, index);
                                if let Some(rect) = row.expanded_anchor_rect(&measure, key) {
                                    anchor_top = start + rect.top() - origin;
                                }
                            }
                        }
                        let delta = visible.top() + y - anchor_top;
                        if delta.abs() > 0.5 {
                            ui.scroll_with_delta_animation(
                                egui::vec2(0., delta),
                                egui::style::ScrollAnimation::none(),
                            );
                            ui.ctx().request_discard("preserve Intent history anchor");
                        }
                        jumped = target == Some(key);
                    }
                }
                // Advance past the full virtual extent, not only its painted rows,
                // before laying out questions or targeting the document end.
                let measured = ui
                    .scope(|ui| {
                        list.list.ui_custom_layout(ui, rows.len(), |ui, row_index| {
                            let row = &rows[row_index];
                            let top = ui.next_widget_position().y;
                            row.show(ui, app, index);
                            let bottom = ui.next_widget_position().y;
                            if next_anchor.is_none()
                                && bottom > visible.top()
                                && top < visible.bottom()
                            {
                                next_anchor = Some(row.anchor(ui, top, visible));
                            }
                            1
                        })
                    })
                    .inner;
                measured_to_end = measured.item_range.end == rows.len();
                for q in &questions {
                    let root = commands
                        .iter()
                        .find(|c| c.id == q.command_id)
                        .map_or(stable, RunnerCommand::session_root);
                    let composer = question.map(|active| {
                        (
                            root,
                            (active.id != q.id).then_some(crate::tr!(
                                "Beantworte zuerst die andere offene Rückfrage."
                            )),
                        )
                    });
                    ui.push_id(("intent-answer", q.id), |ui| {
                        conversation::question_with_composer(ui, q, Some(app), composer)
                    });
                    let height = conversation::line_height(ui);
                    ui.add_space(height);
                }
                if selection_delta != 0. {
                    ui.scroll_with_delta(egui::vec2(0., -selection_delta));
                }
                if preparing || jump_to_end {
                    ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                }
            });
            viewport.top()
        });
    if jumped {
        state.jump = None;
    }
    conversation::settle_transcript_end(ui.ctx(), &scroll, follow, passive || jump_to_end);
    state.anchor = next_anchor.map(|(key, y)| (key, y - (scroll.state.offset.y - scroll.inner)));
    let over = ui
        .ctx()
        .pointer_hover_pos()
        .is_some_and(|p| scroll.inner_rect.contains(p));
    if jumped {
        app.tabs[index].follow = false;
    } else if over && ui.input(|i| i.raw_scroll_delta.y != 0. || i.pointer.any_down()) {
        app.tabs[index].follow =
            scroll.state.offset.y + scroll.inner_rect.height() >= scroll.content_size.y - 4.;
    }
    ui.data_mut(|d| d.insert_temp(selection_id, selection));
    app.put_list(list_key, list);
    let at_bottom =
        scroll.state.offset.y + scroll.inner_rect.height() >= scroll.content_size.y - 1.;
    #[cfg(test)]
    ui.data_mut(|d| d.remove::<egui::Rect>(egui::Id::new("test-intent-jump-end")));
    if !preparing && !at_bottom {
        egui::Area::new(egui::Id::new(("intent-jump-end", id)))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(egui::pos2(
                scroll.inner_rect.center().x,
                scroll.inner_rect.bottom() - 8.,
            ))
            .show(ui.ctx(), |ui| {
                let button =
                    design::button(ui, egui::Button::new(crate::tr!("Zum Ende springen")), None);
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-intent-jump-end"), button.rect));
                if button.clicked() {
                    app.tabs[index].scroll_to_end = true;
                    ui.ctx().request_repaint();
                }
            });
    }
    if preparing {
        let at_end = measured_to_end
            && (scroll.inner - scroll.state.offset.y).abs() < 0.5
            && scroll.state.offset.y + scroll.inner_rect.height() >= scroll.content_size.y - 1.;
        let layout = egui::util::hash(&(
            &state.layout,
            state.revision,
            state.native_revision,
            scroll.inner_rect.width().to_bits(),
            scroll.inner_rect.height().to_bits(),
            scroll.content_size.y.to_bits(),
            scroll.state.offset.y.to_bits(),
        ));
        state.presented = at_end && state.prepared_layout == Some(layout);
        state.prepared_layout = at_end.then_some(layout);
        if state.presented && state.jump.is_none() {
            app.tabs[index].follow = true;
        }
        ui.ctx()
            .request_discard("complete Intent layout before its first visible frame");
    }
    conversation::show_tool_dialog(ui.ctx(), &native, app.online);
    #[cfg(test)]
    ui.data_mut(|d| {
        d.insert_temp(
            egui::Id::new("test-intent-history-scroll"),
            (scroll.id, scroll.inner_rect, scroll.state.offset.y),
        );
        d.insert_temp(egui::Id::new("test-intent-history-visible"), !preparing);
        d.insert_temp(
            egui::Id::new("test-intent-history-geometry"),
            (scroll.content_size, scroll.inner, measured_to_end),
        );
    });
    app.tabs[index].intent_history.commands = state.commands.clone();
    app.tabs[index].intent_history = state;
}
