// Infrastructure graph geometry and painting, in the existing module context.
include!("card.rs");
const CARD_GAP: f32 = 24.0;
const NODE_FILL: Color32 = Color32::from_rgb(29, 34, 43);
const MIN_NODE_WIDTH: f32 = 200.0;
const STANDARD_COLUMN_GAP: f32 = 40.0;
const LOCAL_RETURN_COLUMN_GAP: f32 = 72.0;

fn edge_route(a: Rect, b: Rect, server_on_left: bool, row: usize, rows: usize) -> [Pos2; 4] {
    let mut start = a.right_center();
    let mut end = b.left_center();
    // Keep the first server/runner lane horizontal even when the runner's
    // extra role row makes its card taller than the server card.
    if server_on_left && row == 0 && (b.top()..=b.bottom()).contains(&start.y) {
        end.y = start.y;
    }
    let mut fraction = 0.5;
    if row > 0 {
        // Separate ports at the server. Put the elbow of each lower branch
        // closer to the server so it cannot cross an earlier branch.
        let port_step = (72.0 / (rows - 1) as f32).min(24.0);
        let depth = row as f32 / (rows - 1) as f32;
        if server_on_left {
            start.y += row as f32 * port_step;
            fraction = 0.75 - 0.25 * depth;
        } else {
            end.y += row as f32 * port_step;
            fraction = 0.25 + 0.25 * depth;
        }
    }
    let elbow = egui::lerp(start.x..=end.x, fraction);
    [
        start,
        Pos2::new(elbow, start.y),
        Pos2::new(elbow, end.y),
        end,
    ]
}

fn local_runner_route(server: Rect, runner: Rect, row: usize, rows: usize) -> [Pos2; 4] {
    let depth = row as f32 / rows.saturating_sub(1).max(1) as f32;
    let end = runner.right_center();
    let gap = server.left() - end.x;
    // Clear the server card, then return directly into the runner's right port.
    let start = server.right_bottom() - Vec2::new(0.0, 10.0 + 10.0 * depth);
    let right = start.x + gap * (0.34 + 0.10 * depth);
    [
        start,
        Pos2::new(right, start.y),
        Pos2::new(right, end.y),
        end,
    ]
}

fn graph(
    ui: &mut egui::Ui,
    id: &str,
    graph: &Graph,
    removable: &[(String, RunnerId)],
    loading: &[(String, &str)],
) -> Option<RunnerNodeAction> {
    let mut remove = None;
    if graph.columns.iter().all(|(_, nodes)| nodes.is_empty()) {
        ui.colored_label(
            MUTED,
            crate::tr!("Keine Runner oder Instanzen in diesem Bereich gemeldet."),
        );
        return None;
    }
    let n = graph.columns.len();
    let client_rows = graph
        .edges
        .iter()
        .filter(|(_, to, _)| to == "server")
        .count();
    let column_gap = if n == 3 && graph.columns[0].1.len() > client_rows {
        LOCAL_RETURN_COLUMN_GAP
    } else {
        STANDARD_COLUMN_GAP
    };
    let width = ui
        .available_width()
        .max(n as f32 * (MIN_NODE_WIDTH + column_gap));
    let col = width / n as f32;
    let node_width = (col - column_gap).min(280.0);
    let layouts = graph
        .columns
        .iter()
        .flat_map(|(_, nodes)| nodes)
        .map(|node| (node.id.as_str(), card_layout(ui, node, node_width)))
        .collect::<std::collections::BTreeMap<_, _>>();
    let height = 40.0
        + graph
            .columns
            .iter()
            .map(|(_, nodes)| {
                nodes
                    .iter()
                    .map(|node| layouts[node.id.as_str()].height + CARD_GAP)
                    .sum::<f32>()
            })
            .fold(0.0, f32::max);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let mut placements = vec![];
    for (column, (title, nodes)) in graph.columns.iter().enumerate() {
        let x = rect.left() + col * (column as f32 + 0.5);
        ui.painter().text(
            Pos2::new(x, rect.top() + 14.0),
            egui::Align2::CENTER_CENTER,
            title,
            FontId::proportional(14.0),
            MUTED,
        );
        let mut top = rect.top() + 42.0;
        for (row, node) in nodes.iter().enumerate() {
            let height = layouts[node.id.as_str()].height;
            let center = Pos2::new(x, top + height * 0.5);
            placements.push((
                node,
                Rect::from_center_size(center, Vec2::new(node_width, height)),
                column,
                row,
            ));
            top += height + CARD_GAP;
        }
    }
    let mut internet_badges = Vec::new();
    for (from, to, color) in &graph.edges {
        let restarting_edge = loading.iter().any(|(key, _)| key == from || key == to);
        let color = if restarting_edge { BLUE } else { *color };
        let a = placements.iter().find(|(node, ..)| node.id == *from);
        let b = placements.iter().find(|(node, ..)| node.id == *to);
        if let (Some((source, a, _, source_row)), Some((destination, b, dest_col, dest_row))) =
            (a, b)
        {
            let from_server = from == "server";
            let (route, center) = if from_server && *dest_col == 0 {
                let route = local_runner_route(
                    *a,
                    *b,
                    *dest_row - client_rows,
                    graph.columns[0].1.len() - client_rows,
                );
                (route.to_vec(), route[2].lerp(route[3], 0.5))
            } else {
                let (row, rows) = if from_server {
                    (*dest_row, graph.columns[*dest_col].1.len())
                } else if to == "server" {
                    (*source_row, client_rows)
                } else {
                    (0, 1)
                };
                let route = edge_route(*a, *b, from_server, row, rows);
                (route.to_vec(), route[1].lerp(route[2], 0.5))
            };
            let target = if from_server {
                route[0]
            } else {
                route[route.len() - 1]
            };
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    egui::Id::new(("test-infrastructure-edge-target", from, to)),
                    target,
                );
                d.insert_temp(
                    egui::Id::new(("test-infrastructure-edge-route", from, to)),
                    route.clone(),
                );
            });
            ui.painter().add(egui::epaint::PathShape::line(
                route,
                Stroke::new(2.0_f32, color.gamma_multiply(0.55)),
            ));
            ui.painter().circle_filled(target, 5.0, color);
            let internet = (to == "server"
                && (graph.internet_client.as_ref() == Some(from)
                    || graph.internet_clients.contains(from)))
                || (from_server && graph.internet_runners.contains(to));
            if internet {
                internet_badges.push((center, ui.id().with(("internet-link", from, to))));
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new(("test-infrastructure-internet-edge", from, to)),
                        center,
                    )
                });
            }
            let compatibility = if from_server {
                destination.compatibility.as_ref()
            } else {
                source.compatibility.as_ref()
            };
            if let Some(compatibility) = compatibility
                .filter(|c| !internet && !restarting_edge && c.state != CompatibilityState::Unknown)
            {
                ui.painter()
                    .circle_filled(center, 13.0, Color32::from_rgb(21, 25, 32));
                ui.painter().text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    compatibility.icon(),
                    FontId::proportional(19.0),
                    compatibility.color(),
                );
                let badge = crate::design::InfoTooltip::new(
                    format!("{} / {}", source.title, destination.title),
                    "",
                )
                .section(
                    crate::tr!("Kompatibilität"),
                    format!("{}\n{}", compatibility.label, compatibility.detail),
                )
                .show(ui.interact(
                    Rect::from_center_size(center, Vec2::splat(26.0)),
                    ui.id().with(("compatibility-edge", from, to)),
                    Sense::hover(),
                ));
                badge.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Label,
                        true,
                        format!(
                            "{} / {}: {}",
                            source.title, destination.title, compatibility.label
                        ),
                    )
                });
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new(("test-infrastructure-compatibility-edge", from, to)),
                        badge.rect,
                    )
                });
            }
        }
    }
    for (center, id) in internet_badges {
        crate::connection_info::internet_link_badge(ui, ui.painter(), center, id);
    }
    for (node, rect, column, ..) in placements {
        let loading_label = loading
            .iter()
            .find(|(key, _)| key == &node.id)
            .map(|(_, label)| *label);
        let is_restarting = loading_label.is_some();
        let cloud = column == 2 || node.id == "server" && graph.internet;
        let runner_id = node
            .id
            .strip_prefix("runner:")
            .and_then(|id| id.parse::<RunnerId>().ok());
        let managed_runner = removable.iter().find(|(key, _)| key == &node.id);
        let restart_rect =
            Rect::from_center_size(rect.right_top() - Vec2::new(34.0, 0.0), Vec2::splat(26.0));
        let response = ui.interact(
            rect,
            ui.id().with((id, &node.id)),
            if runner_id.is_some() && !is_restarting {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let response = if let Some(runner) = runner_id.filter(|_| !is_restarting) {
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    true,
                    node.role.as_ref().map_or_else(
                        || node.title.clone(),
                        |role| format!("{} · {role}", node.title),
                    ),
                )
            });
            if response.clicked()
                && !(managed_runner.is_some()
                    && response
                        .interact_pointer_pos()
                        .is_some_and(|pos| restart_rect.contains(pos)))
            {
                remove = Some(RunnerNodeAction::Details(runner));
            }
            response
        } else {
            response
        };
        let hovered = response.hovered() && !is_restarting;
        let border = if is_restarting { BLUE } else { node.color };
        ui.painter().rect_filled(
            rect,
            10,
            if hovered {
                Color32::from_rgb(45, 55, 70)
            } else {
                crate::design::tile_fill(NODE_FILL)
            },
        );
        ui.painter().rect_stroke(
            rect,
            10,
            Stroke::new(
                if hovered { 1.5_f32 } else { 1.0_f32 },
                border.gamma_multiply(if hovered { 1.0 } else { 0.5 }),
            ),
            egui::StrokeKind::Inside,
        );
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new(("test-overview-node", id, &node.id)), rect));
        if let Some(label) = loading_label {
            response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Label,
                    true,
                    format!("{}: {label}", node.title),
                )
            });
            if ui.is_rect_visible(rect) {
                let center = rect.center();
                let title = ui.painter().layout_job(crate::design::elided_text_job(
                    node.title.clone(),
                    FontId::proportional(16.0),
                    ui.visuals().text_color(),
                    rect.width() - 28.0,
                    1,
                ));
                ui.painter().galley(
                    rect.left_top() + Vec2::new(14.0, 12.0),
                    title,
                    ui.visuals().text_color(),
                );
                egui::Spinner::new().color(BLUE).paint_at(
                    ui,
                    Rect::from_center_size(center - Vec2::new(0.0, 12.0), Vec2::splat(32.0)),
                );
                ui.painter().text(
                    center + Vec2::new(0.0, 20.0),
                    egui::Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(14.0),
                    ui.visuals().text_color(),
                );
            }
            continue;
        }
        ui.painter().text(
            rect.left_top() + Vec2::new(14.0, 23.0),
            egui::Align2::LEFT_CENTER,
            node.icon,
            FontId::proportional(25.0),
            node.color,
        );
        let title_job = crate::design::elided_text_job(
            node.title.clone(),
            FontId::proportional(16.0),
            ui.visuals().text_color(),
            rect.width()
                - 60.0
                - if removable.iter().any(|(key, _)| key == &node.id) {
                    34.0
                } else {
                    0.0
                }
                - if cloud { 30.0 } else { 0.0 },
            1,
        );
        let title = ui.painter().layout_job(title_job);
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                egui::Id::new(("test-infrastructure-title", &node.id)),
                Rect::from_min_size(rect.left_top() + Vec2::new(48.0, 12.0), title.size()),
            )
        });
        ui.painter()
            .with_clip_rect(rect.shrink(8.0).intersect(ui.clip_rect()))
            .galley(
                rect.left_top() + Vec2::new(48.0, 12.0),
                title,
                ui.visuals().text_color(),
            );
        if cloud {
            let center = rect.right_top() + Vec2::new(-16.0, 18.0);
            ui.painter().text(
                center,
                egui::Align2::CENTER_CENTER,
                egui_phosphor::regular::CLOUD,
                FontId::proportional(20.0),
                MUTED,
            );
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    egui::Id::new(("test-infrastructure-cloud", &node.id)),
                    Rect::from_center_size(center, Vec2::splat(24.0)),
                )
            });
        }
        for row in &layouts[node.id.as_str()].rows {
            let position = rect.left_top() + Vec2::new(14.0, row.y);
            #[cfg(test)]
            {
                let bounds = Rect::from_min_size(position, row.galley.size());
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::new(("test-infrastructure-row", &node.id, row.key)),
                        bounds,
                    );
                    if row.key == "address" {
                        d.insert_temp(egui::Id::new(("test-infrastructure-ip", &node.id)), bounds);
                    }
                    if row.key == "version" {
                        d.insert_temp(
                            egui::Id::new(("test-infrastructure-version", &node.id)),
                            bounds,
                        );
                    }
                    if let Some(resources) = &node.resources {
                        let index = match row.key {
                            "resources" => Some(0),
                            "host-resources" => Some(1),
                            _ => None,
                        };
                        if let Some(index) = index {
                            d.insert_temp(
                                egui::Id::new((
                                    "test-infrastructure-resource",
                                    &node.id,
                                    &resources.lines[index],
                                )),
                                bounds,
                            );
                        }
                    }
                });
            }
            ui.painter().galley(position, row.galley.clone(), row.color);
        }
        // A disabled action still needs its own explanation, not the card's overview.
        let action_hovered = managed_runner.is_some()
            && ui.input(|input| {
                input.pointer.hover_pos().is_some_and(|position| {
                    restart_rect.contains(position)
                        || Rect::from_center_size(rect.right_top(), Vec2::splat(26.0))
                            .contains(position)
                })
            });
        if !action_hovered {
            response.clone().on_hover_ui(|ui| problem_tooltip(ui, node));
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Label,
                true,
                format!(
                    "{} · {}{} · {} · {}{}{}{}{}{}",
                    node.title,
                    node.address
                        .as_ref()
                        .map_or_else(String::new, |address| format!("{address} · ")),
                    node.status,
                    node.activity,
                    node.version,
                    node.sync
                        .as_ref()
                        .map_or_else(String::new, |(sync, _)| format!(" · {sync}")),
                    node.resources
                        .as_ref()
                        .map_or_else(String::new, |resources| format!(
                            " · {}",
                            resources.lines.join(" · ")
                        )),
                    if node.problems.is_empty() {
                        String::new()
                    } else {
                        format!(
                            " · {}: {}",
                            crate::tr!("Probleme"),
                            node.problems
                                .iter()
                                .map(|(problem, _)| problem.as_str())
                                .collect::<Vec<_>>()
                                .join("\n")
                        )
                    },
                    node.service
                        .as_ref()
                        .map_or_else(String::new, |service| format!(" · {service}")),
                    node.resources
                        .as_ref()
                        .map_or_else(String::new, |resources| format!(" · {}", resources.detail)),
                ),
            )
        });
        if let Some((_, runner)) = managed_runner {
            let button_rect = Rect::from_center_size(rect.right_top(), Vec2::splat(26.0));
            let button = ui
                .interact(
                    button_rect,
                    ui.id().with(("remove-local-runner", runner)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(crate::tr!("Lokalen Runner entfernen"));
            ui.painter().circle_filled(
                button_rect.center(),
                13.0,
                if button.hovered() {
                    crate::design::HOVER_FILL
                } else {
                    Color32::from_rgb(29, 34, 43)
                },
            );
            ui.painter().circle_stroke(
                button_rect.center(),
                13.0,
                Stroke::new(1.0_f32, crate::design::SEPARATOR_COLOR),
            );
            ui.painter().text(
                button_rect.center(),
                egui::Align2::CENTER_CENTER,
                egui_phosphor::regular::X,
                FontId::proportional(14.0),
                ui.visuals().text_color(),
            );
            button.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    true,
                    crate::tr!("Lokalen Runner entfernen"),
                )
            });
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    egui::Id::new(("test-local-runner-remove", *runner)),
                    button.rect,
                )
            });
            if button.clicked() {
                remove = Some(RunnerNodeAction::Remove(*runner));
            }
            let restart_id = ui.id().with(("restart-local-runner", runner));
            let restart = ui
                .interact(restart_rect, restart_id, Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(crate::tr!("Lokalen Runner neu starten"));
            ui.painter().circle_filled(
                restart_rect.center(),
                13.0,
                if restart.hovered() {
                    crate::design::HOVER_FILL
                } else {
                    Color32::from_rgb(29, 34, 43)
                },
            );
            ui.painter().text(
                restart_rect.center(),
                egui::Align2::CENTER_CENTER,
                egui_phosphor::regular::ARROWS_CLOCKWISE,
                FontId::proportional(14.0),
                ui.visuals().text_color(),
            );
            restart.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Button,
                    restart.enabled(),
                    crate::tr!("Lokalen Runner neu starten"),
                )
            });
            #[cfg(test)]
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    egui::Id::new(("test-local-runner-restart", *runner)),
                    restart.rect,
                )
            });
            if restart.clicked() {
                remove = Some(RunnerNodeAction::Restart(*runner));
            }
        }
    }
    remove
}
