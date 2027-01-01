use super::*;

impl App {
    pub fn draw_shell(&mut self, ctx: &egui::Context) {
        let chrome = crate::render_profile::Span::new("shell.chrome");
        self.session_attachment_target = None;
        self.question_attachment_target = None;
        crate::project_sync_view::poll_status(self, ctx);
        crate::project_sync_view::cli::poll(self);
        crate::tab_activity::poll(self, ctx);
        if !self.online {
            self.enter_offline_mode();
            if (!self.connecting || self.error.is_some())
                && !self
                    .available_projects()
                    .iter()
                    .any(|p| Some(p.id) == self.settings.project)
            {
                let first = self.available_projects().first().map(|p| p.id);
                self.set_project(first);
            }
        }
        if let Some(snapshot) = &self.snapshot {
            let now = crate::overview::now_ms();
            self.factory_flow
                .observe(&self.server, snapshot, self.online, now);
            let indexed = self
                .navigation_counts
                .iter()
                .filter_map(|c| c.overview_wait_yellow_at_ms)
                .chain(
                    self.project_picker
                        .values()
                        .filter_map(|p| p.overview_wait_yellow_at_ms),
                );
            let tickets = snapshot.tickets.iter().filter_map(|t| {
                t.state_changed_unix_ms
                    .checked_add(t.status.wait_yellow_after_ms()?)
            });
            if let Some(next) = tickets.chain(indexed).filter(|at| *at > now).min() {
                ctx.request_repaint_after(std::time::Duration::from_millis(next - now));
            }
        }
        // Migrate the former settings page from saved desktop navigation.
        if self.settings.page == Page::Settings {
            self.settings.page = Page::Tasks;
            self.settings_dirty = true;
            self.dialog = Some(Dialog::FactorySettings);
        }
        let snapshot = self.snapshot.clone();
        let _global_header = egui::TopBottomPanel::top("global-header")
            .exact_height(HEADER_HEIGHT)
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(17, 20, 26))
                    .inner_margin(egui::Margin {
                        bottom: 0,
                        ..egui::Margin::same(HEADER_PADDING)
                    }),
            )
            .show(ctx, |ui| {
                self.header_logo_and_status(ui);
                let collapsed = self.settings.sidebar_collapsed;
                let side_width = if collapsed { 56.0 } else { SIDEBAR_WIDTH };
                let toggle_rect = egui::Rect::from_min_size(
                    egui::pos2(
                        side_width - 6.0 - design::ICON_BUTTON_SIZE,
                        HEADER_HEIGHT - design::ICON_BUTTON_SIZE,
                    ),
                    egui::Vec2::splat(design::ICON_BUTTON_SIZE),
                );
                let mut toggle_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("sidebar-toggle")
                        .max_rect(toggle_rect),
                );
                let toggle = design::flat_icon_button(
                    &mut toggle_ui,
                    if collapsed {
                        egui_phosphor::regular::CARET_DOUBLE_RIGHT
                    } else {
                        egui_phosphor::regular::CARET_DOUBLE_LEFT
                    },
                    if collapsed {
                        crate::tr!("Menü ausklappen")
                    } else {
                        crate::tr!("Menü einklappen")
                    },
                    None,
                );
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-sidebar-toggle"), toggle.rect));
                if toggle.clicked() {
                    self.settings.sidebar_collapsed = !collapsed;
                    self.settings_dirty = true;
                }
                if !self.tabs.is_empty() {
                    ui.add_space(design::ICON_BUTTON_SIZE + HEADER_ROW_GAP);
                    ui.horizontal(|ui| {
                        ui.add_space(if self.settings.sidebar_collapsed {
                            56.0
                        } else {
                            SIDEBAR_WIDTH
                        });
                        self.header_tabs(ui);
                    });
                }
            });
        #[cfg(test)]
        ctx.data_mut(|d| {
            d.insert_temp(
                egui::Id::new("test-global-header"),
                _global_header.response.rect,
            )
        });
        self.draw_sidebar(ctx, snapshot.as_deref());
        let session_index = self
            .active_tab
            .checked_sub(1)
            .filter(|&index| index < self.tabs.len());
        let _header = egui::TopBottomPanel::top("breadcrumb")
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(egui::Margin {
                        bottom: 0,
                        ..egui::Margin::symmetric(22, PAGE_HEADER_PADDING)
                    }),
            )
            .show(ctx, |ui| {
                if let Some(index) = session_index {
                    self.session_header(ui, index);
                } else {
                    let page = self.page();
                    let project = (!page.global()).then(|| self.project()).flatten();
                    let name = project.map_or("Factory", |p| p.name.as_str());
                    let breadcrumb = if !page.global() && self.available_projects().is_empty() {
                        "Factory".to_owned()
                    } else {
                        format!("{name}  ›  {}", page.title())
                    };
                    let breadcrumb = egui::Label::new(
                        RichText::new(breadcrumb).size(design::PAGE_TITLE_FONT_SIZE),
                    )
                    .truncate();
                    let chat_project = project
                        .filter(|_| matches!(page, Page::Overview | Page::Releases))
                        .map(|p| p.id);
                    let no_project = project.is_none();
                    page_header_row(ui, |ui| {
                        if matches!(page, Page::Sessions | Page::Tasks) {
                            let blocked = design::no_project(no_project)
                                .or_else(|| design::no_project(self.settings.project.is_none()))
                                .or_else(|| {
                                    design::offline(self.online || page.available_offline())
                                })
                                .or_else(|| {
                                    (page == Page::Sessions)
                                        .then(|| {
                                            self.snapshot.as_deref().and_then(|s| {
                                                crate::directs::create_blocked(self, s)
                                            })
                                        })
                                        .flatten()
                                });
                            let label = if page == Page::Tasks {
                                crate::tr!("Neue Aufgabe")
                            } else {
                                crate::tr!("Neuer Chat")
                            };
                            let icon = if page == Page::Sessions {
                                egui_phosphor::regular::CHAT_CIRCLE
                            } else {
                                egui_phosphor::regular::PLUS
                            };
                            let add = ui
                                .with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let add = design::navigation_action_button(
                                            ui, icon, label, blocked, false,
                                        );
                                        let hidden = if page == Page::Tasks {
                                            &mut self.settings.hide_intent_session_activity
                                        } else {
                                            &mut self.settings.hide_chat_session_activity
                                        };
                                        let activity =
                                            design::opencode_activity_toggle(ui, !*hidden);
                                        #[cfg(test)]
                                        ui.data_mut(|d| {
                                            d.insert_temp(
                                                egui::Id::new(("test-list-cli-toggle", page)),
                                                activity.rect,
                                            )
                                        });
                                        if activity.clicked() {
                                            *hidden = !*hidden;
                                            self.settings_dirty = true;
                                        }
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| ui.add(breadcrumb),
                                        );
                                        add
                                    },
                                )
                                .inner;
                            #[cfg(test)]
                            ui.data_mut(|d| {
                                d.insert_temp(
                                    egui::Id::new(("test-list-header-add", page)),
                                    (add.rect, add.enabled()),
                                )
                            });
                            if add.clicked() {
                                if page == Page::Tasks {
                                    self.new_task();
                                } else if let Some(project) = self.settings.project {
                                    crate::directs::create(self, project);
                                }
                            }
                        } else if let Some(project) = chat_project {
                            let open = ui
                                .with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if page == Page::Overview {
                                            let _right = ui.available_rect_before_wrap().right();
                                            let activity = design::opencode_activity_toggle(
                                                ui,
                                                !self.settings.hide_overview_session_activity,
                                            );
                                            if activity.clicked() {
                                                self.settings.hide_overview_session_activity =
                                                    !self.settings.hide_overview_session_activity;
                                                self.settings_dirty = true;
                                                self.factory_flow.reset_card_positions();
                                            }
                                            #[cfg(test)]
                                            ui.data_mut(|d| {
                                                d.insert_temp(
                                                    egui::Id::new("test-flow-session-activity"),
                                                    activity.rect,
                                                );
                                                d.insert_temp(
                                                    egui::Id::new("test-flow-right-edge"),
                                                    _right,
                                                );
                                            });
                                        }
                                        if page == Page::Releases {
                                            crate::releases::new_release_button(ui, self);
                                        }
                                        let open = design::button(
                                            ui,
                                            egui::Button::new(format!(
                                                "{}  {}",
                                                egui_phosphor::regular::CHAT_CIRCLE,
                                                crate::tr!("Neuer Chat")
                                            )),
                                            design::offline(self.online),
                                        );
                                        if page == Page::Overview {
                                            ui.label(crate::tr!("Fragen oder Probleme?"));
                                        }
                                        if page == Page::Releases {
                                            ui.label(crate::tr!("Release-Script ändern?"));
                                        }
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| ui.add(breadcrumb),
                                        );
                                        open
                                    },
                                )
                                .inner;
                            #[cfg(test)]
                            ui.data_mut(|d| {
                                d.insert_temp(egui::Id::new("test-header-new-chat"), open.rect)
                            });
                            if open.clicked() {
                                crate::directs::create(self, project);
                            }
                        } else if let Some(project) = self
                            .settings
                            .project
                            .filter(|_| page == Page::Synchronization)
                        {
                            crate::project_agents::refresh_navigation_role(self, ui, project);
                            let open = ui
                                .with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        crate::project_sync_view::cli::header_toggle(ui, self);
                                        let color = crate::project_agents::navigation_role_working(
                                            self, project, "merger",
                                        )
                                        .then(|| {
                                            if self.factory_flow.animations_enabled() {
                                                crate::connection_info::pulse_color(ui.ctx(), BLUE)
                                            } else {
                                                BLUE
                                            }
                                        });
                                        let open = design::status_icon_button(
                                            ui,
                                            egui_phosphor::regular::PLUGS_CONNECTED,
                                            crate::tr!("Integrator öffnen"),
                                            design::offline(self.online),
                                            color,
                                        );
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| ui.add(breadcrumb),
                                        );
                                        open
                                    },
                                )
                                .inner;
                            #[cfg(test)]
                            ui.data_mut(|d| {
                                d.insert_temp(egui::Id::new("test-header-integrator"), open.rect)
                            });
                            if open.clicked() {
                                if let Some(integration) =
                                    crate::project_sync_view::state(self, project)
                                        .and_then(|state| state.integration.check.as_ref())
                                        .map(|check| check.integration)
                                {
                                    crate::project_merger_view::open_validation(
                                        self,
                                        project,
                                        integration,
                                    );
                                } else {
                                    crate::project_merger_view::open(self, project);
                                }
                            }
                        } else {
                            ui.add(breadcrumb);
                        }
                    });
                    ui.expand_to_include_y(ui.min_rect().bottom() + f32::from(PAGE_HEADER_PADDING));
                }
            });
        #[cfg(test)]
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-page-header"), _header.response.rect));
        let session_visible = self.active_tab != 0;
        {
            use factory_protocol::desktop_reads::{Bucket, ViewQuery};
            self.retain_indexed_contexts();
            let mut query = ViewQuery {
                project: self.settings.project,
                navigation_project: self.settings.project,
                overview_project: self.settings.project,
                ..Default::default()
            };
            if let Some(tab) = self
                .active_tab
                .checked_sub(1)
                .and_then(|i| self.tabs.get(i))
            {
                if tab.merger && tab.awaiting_session {
                    query.view = "metadata".into();
                } else {
                    query.view = "intent".into();
                    query.intent = tab.intent;
                    if let Some(direct) = tab.direct_id {
                        query.direct = Some(direct);
                        query.project = Some(tab.project);
                    } else {
                        query.session = Some(tab.root);
                    }
                }
            } else {
                query.view = match self.page() {
                    Page::Tasks => "tasks",
                    Page::Overview if query.project.is_some() => "overview",
                    Page::Infrastructure => "infrastructure",
                    Page::Sessions
                    | Page::Orchestrator
                    | Page::Reviewer
                    | Page::Supervisor
                    | Page::Memorizer
                    | Page::Merger => "sessions",
                    _ => "metadata",
                }
                .into();
                if matches!(query.view.as_str(), "tasks" | "sessions") {
                    query.q = self.query.clone();
                }
                if query.view == "tasks" {
                    query.bucket = match self.task_filter {
                        1 => Bucket::Draft,
                        2 => Bucket::Archive,
                        _ => Bucket::Active,
                    };
                }
                if query.view == "sessions" {
                    query.closed = self.sessions_closed;
                    query.archived = self
                        .settings
                        .archived_orchestrator_failures
                        .iter()
                        .copied()
                        .collect();
                    query.role = session_query_role(self.page()).into();
                }
            }
            self.backend.set_desktop_scope(query);
        }
        drop(chrome);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(22, 25, 31))
                    .inner_margin(
                        if (session_visible && self.online)
                            || (!session_visible && self.page() == Page::Overview)
                        {
                            0
                        } else {
                            24
                        },
                    ),
            )
            .show(ctx, |ui| {
                let _span = crate::render_profile::Span::new("shell.body");
                #[cfg(test)]
                ui.ctx()
                    .data_mut(|d| d.insert_temp(egui::Id::new("test-page-content"), ui.max_rect()));
                #[cfg(test)]
                ui.ctx()
                    .data_mut(|d| d.insert_temp(egui::Id::new("test-view-loading"), false));
                if self.active_tab != 0
                    || !self.online
                    || self.page() != Page::Overview
                    || self.snapshot.is_none()
                {
                    self.factory_flow.reset_card_positions();
                }
                if self.active_tab == 0 {
                    crate::view_background::paint(
                        ui,
                        if self.available_projects().is_empty() && !self.page().global() {
                            Page::Overview
                        } else {
                            self.page()
                        },
                    );
                }
                if self.active_tab == 0
                    && self.snapshot.is_some()
                    && !self.page().global()
                    && self.available_projects().is_empty()
                {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            egui::RichText::new(crate::tr!("Noch kein Projekt angelegt"))
                                .size(24.0)
                                .color(MUTED),
                        );
                    });
                    return;
                }
                if self.active_tab == 0
                    && self.page() == Page::Synchronization
                    && self.settings.project.is_some()
                {
                    crate::project_sync_view::show(ui, self);
                    return;
                }
                if self.active_tab == 0
                    && self.page() == Page::Overview
                    && !self.online
                    && self.connecting
                    && self.error.is_none()
                {
                    crate::overview::show_loading(ui);
                    return;
                }
                if self.connecting
                    && self.error.is_none()
                    && self.snapshot.is_none()
                    && self.page() != Page::Diagnostics
                {
                    use crate::skeleton::{self, Kind};
                    skeleton::show(
                        ui,
                        if session_visible {
                            Kind::Conversation
                        } else {
                            skeleton::for_page(self.page())
                        },
                    );
                    return;
                }
                if !self.online && self.page() != Page::Diagnostics {
                    crate::offline::show(ui, self);
                    return;
                }
                if session_visible {
                    self.session_tab(ui);
                    return;
                }
                if self.page() == Page::Releases && self.settings.project.is_some() {
                    crate::releases::show(ui, self);
                    return;
                }
                // Presence confirms the connection independently of the first view.
                // An older project's snapshot is also unusable for the new selection.
                let stale_view = matches!(self.page(), Page::Overview | Page::Infrastructure)
                    && self.snapshot.as_ref().is_some_and(|s| {
                        crate::model::server_supports(
                            s,
                            factory_protocol::desktop_reads::CAPABILITY,
                        ) && (self.backend.is_connected()
                            || self.desktop_window.is_some()
                            || crate::model::server_supports(
                                s,
                                factory_protocol::desktop_reads::SCROLL_CAPABILITY,
                            ))
                    })
                    && self
                        .desktop_window
                        .as_ref()
                        .is_none_or(|(query, ..)| !self.backend.desktop_scope_is_current(query));
                if stale_view || (self.snapshot.is_none() && self.page() != Page::Diagnostics) {
                    if let Some((_, error)) = self
                        .desktop_view_error
                        .as_ref()
                        .filter(|(query, _)| self.backend.desktop_query_is_current(query))
                    {
                        ui.colored_label(RED, error);
                        return;
                    }
                    #[cfg(test)]
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(egui::Id::new("test-view-loading"), true));
                    crate::skeleton::show(ui, crate::skeleton::for_page(self.page()));
                    return;
                }
                if self.page() == Page::Infrastructure {
                    crate::infrastructure::show(ui, self);
                    return;
                }
                if !self.page().global() && self.settings.project.is_none() {
                    ui.heading(crate::tr!("Projekt auswählen"));
                    return;
                }
                match self.page() {
                    Page::Tasks => self.tasks(ui),
                    Page::Releases => {}
                    Page::Synchronization => {}
                    Page::ProjectActivity => crate::project_agents::show(self, ui),
                    Page::Sessions
                    | Page::Orchestrator
                    | Page::Reviewer
                    | Page::Supervisor
                    | Page::Memorizer
                    | Page::Merger => self.session_list(ui, self.page()),
                    Page::Diagnostics => self.diagnostics(ui),
                    Page::Settings => {}
                    Page::Overview => crate::overview::show(ui, self),
                    Page::Infrastructure => {}
                }
            });
    }
}
