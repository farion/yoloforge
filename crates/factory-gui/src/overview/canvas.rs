use super::*;

pub(crate) fn show_loading(ui: &mut egui::Ui) {
    crate::skeleton::show(ui, crate::skeleton::Kind::Overview);
}

pub(super) fn missing_validation(app: &App, project: ProjectId) -> bool {
    app.project_picker
        .get(&project)
        .and_then(|entry| entry.validation_script)
        == Some(false)
}

pub(super) fn validation_notice(ui: &mut egui::Ui) -> bool {
    egui::Frame::new()
        .fill(AMBER.gamma_multiply(0.12))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(crate::tr!("Kein Validate-Script vorhanden."))
                            .color(AMBER),
                    )
                    .wrap(),
                );
                let link = ui.link(crate::tr!("In einem neuen Chat erstellen"));
                #[cfg(test)]
                ui.ctx().data_mut(|data| {
                    data.insert_temp(egui::Id::new("test-validation-chat-link"), link.rect)
                });
                link.clicked()
            })
            .inner
        })
        .inner
}

pub fn show(ui: &mut egui::Ui, app: &mut App) {
    ordering::poll(app);
    let Some(project) = app.settings.project else {
        return;
    };
    let Some(s) = app.snapshot.clone() else {
        show_loading(ui);
        return;
    };
    // A snapshot from metadata or another view is not an empty Overview.
    let overview_loaded = app.desktop_window.as_ref().is_some_and(|(query, ..)| {
        query.view == "overview"
            && query.project == Some(project)
            && app.backend.desktop_query_is_current(query)
    });
    if !overview_loaded
        && (app.desktop_window.is_some()
            || crate::model::server_supports(
                &s,
                factory_protocol::desktop_reads::SCROLL_CAPABILITY,
            ))
    {
        app.factory_flow.reset_card_positions();
        show_loading(ui);
        return;
    }
    let show_activity = !app.settings.hide_overview_session_activity;
    let needs_validation = missing_validation(app, project);
    let implementation_capacity = s.project_capacity.get(&project);
    let implementation_limit = s
        .projects
        .iter()
        .find(|p| p.id == project && !p.deleted)
        .map(|p| p.max_sessions);
    let project = Some(project);
    let layout = (project, ui.available_width().round() as u32);
    if app.factory_flow.layout != Some(layout) {
        app.factory_flow.reset_card_positions();
        app.factory_flow.layout = Some(layout);
    }
    let confirmed: Vec<_> = app
        .factory_flow
        .accepted
        .iter()
        .copied()
        .filter(|id| {
            !s.tickets
                .iter()
                .any(|ticket| ticket.id == *id && ticket.status.visible_overview_column().is_some())
        })
        .collect();
    for id in confirmed {
        app.factory_flow.hidden.remove(&id);
        app.factory_flow.accepted.remove(&id);
    }
    let lanes = lanes(&s, &app.factory_flow, project);
    app.factory_flow.reconcile_cards(
        &lanes
            .iter()
            .flat_map(|lane| lane.cards.iter().map(|c| c.ticket.id))
            .collect(),
    );
    let changed = app.factory_flow.changed_lanes(&lanes);
    let runs: BTreeMap<_, _> = lanes
        .iter()
        .flat_map(|lane| lane.cards.iter().take(lane.shown_count(&app.factory_flow)))
        .filter_map(|card| overview_activity_run(&s, card.ticket).map(|run| (card.ticket.id, run)))
        .collect();
    let git_activity: BTreeMap<_, Vec<PreviewLine>> = lanes
        .iter()
        .flat_map(|lane| lane.cards.iter().take(lane.shown_count(&app.factory_flow)))
        .filter_map(|card| {
            let lines: Vec<PreviewLine> = overview_git_commands(&s, card.ticket)
                .iter()
                .filter(|line| !line.trim().is_empty())
                .map(|line| {
                    egui::text::LayoutJob::simple(
                        line.clone(),
                        activity_font(),
                        Color32::LIGHT_GRAY,
                        f32::INFINITY,
                    )
                    .into()
                })
                .collect();
            (!lines.is_empty()).then_some((card.ticket.id, lines))
        })
        .collect();
    let mut activity_runs = BTreeSet::new();
    if show_activity {
        activity_runs.extend(runs.values().map(|run| run.id));
    }
    let visible_runs: BTreeSet<_> = runs.values().map(|run| run.id).collect();
    app.factory_flow
        .activity
        .retain(|id, _| visible_runs.contains(id));
    let orchestrating = orchestration_active(&s, project);
    let mut visible_animation = false;
    let gaps = (lanes.len() - 1) as f32;
    let columns = lanes.len() as f32;
    let mut task = None;
    let mut sync_project = None;
    let mut reorder = None;
    let waiting: Vec<_> = lanes[0]
        .cards
        .iter()
        .filter(|card| ordering::movable(&s, card.ticket))
        .map(|card| card.ticket.id)
        .collect();
    relationships::edge_notices(ui, &s, &app.factory_flow);
    let mut selected = None;
    let mut relation_rects = BTreeMap::new();
    let _scroll = egui::ScrollArea::both()
        .id_salt(("factory-flow", project))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if needs_validation && validation_notice(ui) {
                crate::directs::create(app, project.unwrap());
            }
            let inline_activity = |state: &FlowState, run: &RunnerCommand| {
                show_activity && state.activity_lines(Some(run.id)).is_some()
            };
            let reserved_width = 2.0 * CANVAS_SIDE_INSET + design::FLOW_COLUMN_GAP * gaps;
            let width = ui
                .available_width()
                .max(design::FLOW_MIN_CARD_WIDTH * columns + reserved_width);
            let card_width = (width - reserved_width) / columns;
            let stride = card_width + design::FLOW_COLUMN_GAP;
            let preview_height = activity_height(ui);
            let card_heights: BTreeMap<_, _> = lanes
                .iter()
                .flat_map(|lane| lane.cards.iter().take(lane.shown_count(&app.factory_flow)))
                .map(|card| {
                    let width = card_width
                        - if card.ticket.status.permits("accept") {
                            design::INTENT_ACCEPT_WIDTH + design::INTENT_ACCEPT_GAP
                        } else {
                            0.0
                        };
                    (
                        card.ticket.id,
                        card_height(ui, &s, card, width)
                            + design::acceptance_stats(
                                ui,
                                &s,
                                card.ticket,
                                width - 2.0 * CARD_INSET,
                            )
                            .map_or(0.0, |stats| stats.size().y + 4.0)
                            + if runs
                                .get(&card.ticket.id)
                                .is_some_and(|run| inline_activity(&app.factory_flow, run))
                                || show_activity && git_activity.contains_key(&card.ticket.id)
                            {
                                preview_height
                            } else {
                                0.0
                            }
                            + app
                                .factory_flow
                                .close_errors
                                .get(&card.ticket.id)
                                .map_or(0.0, |error| close_error_height(ui, error, width)),
                    )
                })
                .collect();
            app.factory_flow
                .positions
                .retain(|id, _| card_heights.contains_key(id));
            app.factory_flow
                .visible
                .retain(|id, _| card_heights.contains_key(id));
            let lane_height = |lane: &Lane<'_>| {
                let count = lane.shown_count(&app.factory_flow);
                let cards_height = if count == 0 {
                    design::FLOW_CARD_SIZE.y + design::FLOW_CARD_GAP
                } else {
                    lane.cards
                        .iter()
                        .take(count)
                        .map(|card| card_heights[&card.ticket.id] + design::FLOW_CARD_GAP)
                        .sum()
                };
                74.0 + cards_height
                    + if lane.cards.len() > design::FLOW_VISIBLE_CARDS {
                        46.0
                    } else {
                        0.0
                    }
            };
            let height = lanes.iter().map(&lane_height).fold(0.0, f32::max) + CANVAS_TOP + 8.0;
            let height = app
                .factory_flow
                .departures
                .values()
                .map(|ghost| ghost.position.y + ghost.size.y + design::FLOW_CARD_GAP + 8.0)
                .fold(height, f32::max);
            let (canvas, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
            let placements = lanes.each_ref().map(|lane| {
                let origin = canvas.min
                    + egui::vec2(
                        CANVAS_SIDE_INSET + lane.stage as usize as f32 * stride,
                        CANVAS_TOP,
                    );
                (lane, origin, lane_height(lane))
            });
            let clock = app.factory_flow.clock;
            let animate = app.online
                && app.factory_flow.animations_enabled()
                && design::animations_enabled(ui.ctx());
            // Edges connect adjacent stages. Idle edges
            // stay quiet; only observed activity produces moving light packets.
            for pair in placements.windows(2) {
                let [(_, from, _), (next, to, _)] = pair else {
                    unreachable!()
                };
                let active = animate && next.cards.iter().any(Card::starting_execution);
                visible_animation |= active
                    && ui.is_rect_visible(
                        Rect::from_two_pos(
                            *from + egui::vec2(card_width, 26.0),
                            *to + egui::vec2(0.0, 26.0),
                        )
                        .expand(6.0),
                    );
                edge(
                    ui,
                    *from + egui::vec2(card_width, 26.0),
                    *to + egui::vec2(0.0, 26.0),
                    if next.stage == Stage::Result {
                        GREEN
                    } else {
                        BLUE
                    },
                    active,
                    clock,
                );
            }
            let mut cards = Vec::new();
            for (lane, origin, height) in placements {
                let header = Rect::from_min_size(origin, egui::vec2(card_width, HEADER_HEIGHT));
                let active = (lane.stage == Stage::Routing && orchestrating)
                    || lane.cards.iter().any(|c| c.active);
                visible_animation |= active && ui.is_rect_visible(header);
                ui.painter()
                    .rect_filled(header, 10, header_fill(active, animate, clock));
                ui.painter().rect_stroke(
                    header,
                    10,
                    Stroke::new(1.0_f32, design::SEPARATOR_COLOR),
                    egui::StrokeKind::Inside,
                );
                let count = lane.cards.len();
                let title = match (lane.stage, implementation_capacity) {
                    (Stage::Execution, Some(capacity)) => crate::tr!(
                        "{} ({}/{}) · {} auf Platz wartend",
                        lane.title,
                        capacity.occupied,
                        capacity.limit,
                        capacity.waiting
                    ),
                    (Stage::Execution, None) if implementation_limit.is_some() => crate::tr!(
                        "{} ({} Intents) · Limit {}",
                        lane.title,
                        count,
                        implementation_limit.unwrap()
                    ),
                    _ => format!("{} ({count})", lane.title),
                };
                text(
                    ui,
                    header.min + egui::vec2(12.0, 17.0),
                    lane.icon,
                    17.0,
                    ui.visuals().text_color(),
                    20.0,
                );
                text(
                    ui,
                    header.min + egui::vec2(38.0, 18.0),
                    &title,
                    14.0,
                    ui.visuals().text_color(),
                    header.width() - 50.0,
                );
                ui.interact(
                    header,
                    egui::Id::new(("flow-lane-caption", &lane.key)),
                    Sense::hover(),
                )
                .on_hover_text(&title);
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new(("test-flow-lane", &lane.key)), header)
                });
                let expanded = app.factory_flow.expanded.contains(&lane.key);
                let shown = lane.shown_count(&app.factory_flow);
                if lane.cards.is_empty() {
                    text(
                        ui,
                        origin + egui::vec2(12.0, 92.0),
                        crate::tr!("Keine Intents"),
                        13.0,
                        MUTED,
                        card_width - 24.0,
                    );
                }
                let mut row_top = 74.0;
                for c in lane.cards.iter().take(shown) {
                    let target = origin - canvas.min + egui::vec2(0.0, row_top);
                    let card_height = card_heights[&c.ticket.id];
                    row_top += card_height + design::FLOW_CARD_GAP;
                    let position = app.factory_flow.position(
                        c.ticket.id,
                        lane.stage,
                        target,
                        changed[lane.stage as usize],
                    );
                    let mut rect = Rect::from_min_size(
                        canvas.min + position,
                        egui::vec2(card_width, card_height),
                    );
                    app.factory_flow.visible.insert(
                        c.ticket.id,
                        DepartingCard {
                            ticket: c.ticket.clone(),
                            position,
                            size: rect.size(),
                            since: clock,
                            activity: None,
                        },
                    );
                    if let Some(&(since, amount)) = app.factory_flow.returning.get(&c.ticket.id) {
                        rect = rect.translate(egui::vec2(
                            card_width * amount * (1.0 - app.factory_flow.progress(since)),
                            0.0,
                        ));
                    }
                    if !ui.is_rect_visible(rect) {
                        relation_rects.insert(c.ticket.id, rect);
                        continue;
                    }
                    relation_rects.insert(c.ticket.id, rect);
                    visible_animation |= c.has_continuous_animation();
                    cards.push((position.x != target.x, c, rect));
                }
                if lane.cards.len() > design::FLOW_VISIBLE_CARDS {
                    let rect = Rect::from_min_size(
                        origin + egui::vec2(0.0, height - 42.0),
                        egui::vec2(card_width, 38.0),
                    );
                    // Equal-width stacked rows, not variable-width buttons.
                    let toggle_label = if expanded {
                        crate::tr!("Aufgabenstapel zuklappen")
                    } else {
                        crate::tr!("Aufgabenstapel aufklappen")
                    };
                    let response = ui
                        .interact(
                            rect,
                            ui.id().with(("flow-stack", &lane.key)),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(toggle_label);
                    for inset in [0.0, 4.0, 8.0] {
                        let r = rect
                            .translate(egui::vec2(0.0, inset))
                            .shrink2(egui::vec2(inset, 0.0));
                        ui.painter().rect_filled(
                            r,
                            6,
                            if response.hovered() {
                                design::HOVER_FILL
                            } else {
                                design::SEPARATOR_COLOR
                            },
                        );
                    }
                    text(
                        ui,
                        rect.min + egui::vec2(12.0, 10.0),
                        &if expanded {
                            crate::tr!("Weniger anzeigen").into()
                        } else {
                            crate::tr!("{} weitere Intents", lane.cards.len() - shown)
                        },
                        13.0,
                        ui.visuals().text_color(),
                        rect.width() - 24.0,
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, toggle_label)
                    });
                    if response.clicked() {
                        if expanded {
                            app.factory_flow.expanded.remove(&lane.key);
                        } else {
                            app.factory_flow.expanded.insert(lane.key.clone());
                        }
                        ui.ctx().request_repaint();
                    }
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new(("test-flow-stack", &lane.key)), rect)
                    });
                }
            }
            // Draw cards crossing lanes above the cards that make room for them.
            cards.sort_by_key(|&(crossing, _, _)| crossing);
            for (_, c, rect) in cards {
                let (rect, action_rect) =
                    design::intent_card_action_rects(rect, c.ticket.status.permits("accept"));
                let accesses = app
                    .models
                    .factory
                    .value
                    .as_ref()
                    .map_or(&[][..], |settings| settings.accesses.as_slice());
                let run = runs.get(&c.ticket.id).copied();
                let activity = app
                    .factory_flow
                    .activity_lines(run.map(|r| r.id))
                    .or_else(|| git_activity.get(&c.ticket.id).map(Vec::as_slice));
                let inline = run
                    .filter(|run| inline_activity(&app.factory_flow, run))
                    .map(|run| {
                        (
                            intent_run_role(run),
                            last_lines(activity.unwrap_or_default(), ACTIVITY_ROWS),
                        )
                    })
                    .or_else(|| {
                        show_activity
                            .then(|| git_activity.get(&c.ticket.id))
                            .flatten()
                            .map(|lines| {
                                (crate::tr!("Git Merge"), last_lines(lines, ACTIVITY_ROWS))
                            })
                    });
                let visual_activity = inline.map(|(role, lines)| (role.to_owned(), lines.to_vec()));
                // Child bounds never contribute translated animation geometry to the scroll area.
                let mut card_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("flow-card", c.ticket.id))
                        .max_rect(rect),
                );
                card_ui.set_clip_rect(ui.clip_rect().intersect(canvas));
                if let Some(&(since, amount)) = app.factory_flow.returning.get(&c.ticket.id) {
                    card_ui.set_opacity(1.0 - amount * (1.0 - app.factory_flow.progress(since)));
                }
                let mut body_rect = rect;
                if let Some(error) = app.factory_flow.close_errors.get(&c.ticket.id) {
                    body_rect.max.y -= close_error_height(&card_ui, error, rect.width());
                }
                let response = draw_card(
                    &mut card_ui,
                    &s,
                    c,
                    accesses,
                    body_rect,
                    rect.width(),
                    inline,
                    activity,
                    animate,
                    clock,
                );
                if response.hovered() || response.has_focus() {
                    selected = Some(c.ticket.id);
                }
                if let Some(change) = ordering::controls(
                    &mut card_ui,
                    &response,
                    &s,
                    c.ticket,
                    &waiting,
                    app.online && app.factory_flow.order_request.is_none(),
                ) {
                    reorder = Some(change);
                }
                if let Some(visual) = app.factory_flow.visible.get_mut(&c.ticket.id) {
                    visual.activity = visual_activity;
                }
                if let Some(error) = app.factory_flow.close_errors.get(&c.ticket.id) {
                    let error_rect =
                        Rect::from_min_max(body_rect.left_bottom(), rect.right_bottom());
                    card_ui
                        .painter()
                        .rect_filled(error_rect, 4, design::FLOW_TASK_FILL);
                    text(
                        &card_ui,
                        error_rect.min + egui::vec2(8.0, 4.0),
                        error,
                        12.0,
                        RED,
                        error_rect.width() - 16.0,
                    );
                    card_ui
                        .interact(error_rect, card_ui.id().with("close-error"), Sense::hover())
                        .on_hover_text(error);
                }
                if let Some(button_rect) = action_rect {
                    let mut action_ui = card_ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt(("flow-accept", c.ticket.id))
                            .max_rect(button_rect),
                    );
                    app.intent_accept_button(&mut action_ui, &s, c.ticket);
                }
                if response.hovered() {
                    activity_runs.extend(run.map(|r| r.id));
                }
                if c.ticket.status == TicketState::IntegrationQueued {
                    response.context_menu(|ui| {
                        if design::button(
                            ui,
                            egui::Button::new(crate::tr!("Zu Sync")),
                            design::offline(app.online),
                        )
                        .clicked()
                        {
                            sync_project = Some(c.ticket.project_id);
                            ui.close();
                        }
                    });
                }
                if response.clicked() {
                    task = Some(c.ticket.id);
                }
            }
            relationships::paint(
                ui,
                &s,
                selected,
                &relation_rects,
                canvas.top() + CANVAS_TOP + 64.0,
            );
            app.factory_flow.relations = selected;
            app.factory_flow.relation_offscreen = selected.map_or_else(BTreeSet::new, |id| {
                relationships::direct(&s, id)
                    .into_iter()
                    .filter(|(id, _)| {
                        relation_rects
                            .get(id)
                            .is_none_or(|rect| !rect.intersects(ui.clip_rect()))
                    })
                    .map(|(id, _)| id)
                    .collect()
            });
            for ghost in app.factory_flow.departures.values() {
                let progress = app.factory_flow.progress(ghost.since);
                let rect = Rect::from_min_size(
                    canvas.min + ghost.position + egui::vec2(ghost.size.x * progress, 0.0),
                    ghost.size,
                );
                let (rect, action_rect) =
                    design::intent_card_action_rects(rect, ghost.ticket.status.permits("accept"));
                let mut ghost_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("flow-departure", ghost.ticket.id))
                        .max_rect(rect),
                );
                ghost_ui.set_clip_rect(ui.clip_rect().intersect(canvas));
                ghost_ui.disable();
                ghost_ui.set_opacity(1.0 - progress);
                draw_card(
                    &mut ghost_ui,
                    &s,
                    &card(&s, &ghost.ticket),
                    &[],
                    rect,
                    rect.width(),
                    ghost
                        .activity
                        .as_ref()
                        .map(|(role, lines)| (role.as_str(), lines.as_slice())),
                    None,
                    false,
                    clock,
                );
                if let Some(button) = action_rect {
                    let mut action_ui = ghost_ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt(("flow-departure-accept", ghost.ticket.id))
                            .max_rect(button),
                    );
                    design::intent_card_accept_action(
                        &mut action_ui,
                        icons::CHECK,
                        crate::views::intent_action_label(factory_protocol::IntentAction::Accept),
                        None,
                    );
                }
                if design::animations_enabled(ui.ctx()) {
                    ui.ctx().request_repaint();
                }
            }
        });
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(
            egui::Id::new("test-flow-scroll-size"),
            (_scroll.content_size, _scroll.inner_rect.size()),
        )
    });
    #[cfg(test)]
    ui.ctx().data_mut(|data| {
        data.insert_temp(egui::Id::new("test-flow-scroll-rect"), _scroll.inner_rect)
    });
    poll_activity(ui, app, &s, activity_runs);
    if let Some((intent, before)) = reorder {
        ordering::send(app, &s, intent, before);
    }
    if design::animations_enabled(ui.ctx()) && !app.factory_flow.returning.is_empty() {
        ui.ctx().request_repaint();
    }
    if design::animations_enabled(ui.ctx())
        && app.factory_flow.positions.values().any(|motion| {
            motion.realtime && motion.at(app.factory_flow.dismissal_clock) != motion.to
        })
    {
        ui.ctx().request_repaint();
    }
    if let Some(project) = sync_project {
        app.set_project(Some(project));
        app.set_page(crate::model::Page::Synchronization);
    }
    if let Some(ticket) = task.and_then(|id| s.tickets.iter().find(|ticket| ticket.id == id)) {
        if let Some(command) = overview_question_command(&s, ticket) {
            app.view_intent_question(&s, ticket, command);
        } else {
            app.view_intent(ticket.id);
        }
    }
    // Animate observed work and transitions, not the mere existence of cards.
    // Static/acceptance views wake through backend events and App housekeeping.
    if app.online
        && app.factory_flow.animations_enabled()
        && design::animations_enabled(ui.ctx())
        && (visible_animation || app.factory_flow.moving())
    {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
    }
}
