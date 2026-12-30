use super::*;

impl App {
    pub fn draw_shell(&mut self, ctx: &egui::Context) {
        let chrome = crate::render_profile::Span::new("shell.chrome");
        self.session_attachment_target = None;
        self.question_attachment_target = None;
        crate::project_sync_view::poll_status(self, ctx);
        crate::tab_activity::poll(self, ctx);
        if !self.online {
            self.enter_offline_mode();
            if (!self.connecting || self.error.is_some())
                && !self.available_projects().iter().any(|p| Some(p.id) == self.settings.project) {
                let first = self.available_projects().first().map(|p| p.id);
                self.set_project(first);
            }
        }
        if let Some(snapshot) = &self.snapshot {
            let now = crate::overview::now_ms();
            self.factory_flow.observe(&self.server, snapshot, self.online, now);
            let indexed = self.navigation_counts.iter().filter_map(|c| c.overview_wait_yellow_at_ms)
                .chain(self.project_picker.values().filter_map(|p| p.overview_wait_yellow_at_ms));
            let tickets = snapshot.tickets.iter().filter_map(|t| {
                t.state_changed_unix_ms.checked_add(t.status.wait_yellow_after_ms()?)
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
                    egui::pos2(side_width - 6.0 - design::ICON_BUTTON_SIZE,
                        HEADER_HEIGHT - design::ICON_BUTTON_SIZE),
                    egui::Vec2::splat(design::ICON_BUTTON_SIZE));
                let mut toggle_ui = ui.new_child(egui::UiBuilder::new().id_salt("sidebar-toggle").max_rect(toggle_rect));
                let toggle = design::flat_icon_button(&mut toggle_ui,
                        if collapsed { egui_phosphor::regular::CARET_DOUBLE_RIGHT } else { egui_phosphor::regular::CARET_DOUBLE_LEFT },
                        if collapsed { crate::tr!("Menü ausklappen") } else { crate::tr!("Menü einklappen") }, None);
                #[cfg(test)]
                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-sidebar-toggle"), toggle.rect));
                if toggle.clicked() {
                    self.settings.sidebar_collapsed = !collapsed;
                    self.settings_dirty = true;
                }
                if !self.tabs.is_empty() {
                    ui.add_space(design::ICON_BUTTON_SIZE + HEADER_ROW_GAP);
                    ui.horizontal(|ui| {
                        ui.add_space(if self.settings.sidebar_collapsed { 56.0 } else { SIDEBAR_WIDTH });
                        self.header_tabs(ui);
                    });
                }
            });
        #[cfg(test)]
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-global-header"), _global_header.response.rect));
        let _sidebar =
            egui::SidePanel::left("sidebar")
                .exact_width(if self.settings.sidebar_collapsed { 56.0 } else { SIDEBAR_WIDTH })
                .resizable(false)
                .frame(
                    egui::Frame::new()
                        .fill(egui::Color32::from_rgb(19, 22, 28))
                        .inner_margin(0),
                )
                .show(ctx, |ui| {
                    let collapsed = self.settings.sidebar_collapsed;
                    // Keep the content inset, but let scrolling and the scrollbar
                    // cover the entire panel. Moving the bar's outer gap inward
                    // preserves the width reserved for it and thus the menu layout.
                    let scroll = &mut ui.spacing_mut().scroll;
                    scroll.bar_inner_margin += scroll.bar_outer_margin;
                    scroll.bar_outer_margin = 0.0;
                    let viewport_height = ui.available_height() - if collapsed { 12.0 } else { 36.0 };
                    let _menu = egui::ScrollArea::vertical()
                        .id_salt(("sidebar-scroll", collapsed))
                        .scroll_bar_visibility(if collapsed {
                            egui::scroll_area::ScrollBarVisibility::AlwaysHidden
                        } else { egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded })
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Frame::new().inner_margin(if collapsed { 6 } else { 18 }).show(ui, |ui| {
                            if collapsed { ui.spacing_mut().button_padding = egui::vec2(6.0, 6.0); }
                            ui.spacing_mut().item_spacing.y = design::MAIN_MENU_ITEM_GAP;
                            if !collapsed { ui.colored_label(MUTED, crate::tr!("PROJEKT")); }
                            let mut selected_project = self.settings.project;
                            if self.available_projects().is_empty() {
                                let width = ui.available_width();
                                let create = design::accent_button(ui, egui::Button::new(if collapsed { egui_phosphor::regular::FOLDER_PLUS } else { crate::tr!("Projekt anlegen") })
                                    .min_size(egui::vec2(width, 36.0)),
                                    design::offline(self.online).or(self.models.configuration_pending()
                                         .then_some(crate::tr!("Verbindung und OpenCode-Einrichtung werden geprüft …"))), BLUE.gamma_multiply(0.7))
                                     .on_hover_text(crate::tr!("Projekt anlegen"));
                                 create.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, create.enabled(), crate::tr!("Projekt anlegen")));
                                #[cfg(test)]
                                ui.ctx().data_mut(|data| {
                                    data.remove::<(egui::Rect, egui::Rect)>(egui::Id::new("test-project-controls"));
                                    data.insert_temp(egui::Id::new("test-create-first-project"), (create.rect, create.enabled()));
                                });
                                if create.clicked() { self.begin_project_creation(); }
                            } else if collapsed {
                                let _selector = crate::project_logo::rail_picker(ui, self.available_projects(), &mut selected_project,
                                    |project| self.project_overview_attention(snapshot.as_deref(), project),
                                    self.factory_flow.animations_enabled());
                                if selected_project != self.settings.project { self.select_project(selected_project); }
                                let menu = ui.add_enabled_ui(self.online, |ui| {
                                     let response = design::project_menu_button(ui);
                                    design::rail_popup(&response).show(|ui| {
                                        egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height() - 32.0).max(0.0))
                                            .show(ui, |ui| self.project_menu(ui));
                                    });
                                    response
                                }).inner;
                                menu.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, self.online, crate::tr!("Projektmenü")));
                                #[cfg(test)]
                                ui.data_mut(|d| d.insert_temp(egui::Id::new("test-project-controls"), (_selector.rect, menu.rect)));
                                design::disabled_tooltip(menu, design::offline(self.online)).on_hover_text(crate::tr!("Projektmenü"));
                            } else {
                            ui.horizontal(|ui| {
                                let width =
                                     (ui.available_width() - design::RAIL_BUTTON_SIZE.x - ui.spacing().item_spacing.x)
                                        .max(60.0);
                                let _selector = crate::project_logo::project_picker(
                                     ui, width, self.available_projects(), &mut selected_project,
                                     |project| self.project_overview_attention(snapshot.as_deref(), project),
                                     self.factory_flow.animations_enabled(),
                                 );
                                 if selected_project != self.settings.project {
                                     self.select_project(selected_project);
                                }
                                let menu = ui
                                    .add_enabled_ui(self.online, |ui| {
                                         let response = design::project_menu_button(ui);
                                        egui::Popup::menu(&response).show(|ui| self.project_menu(ui));
                                        response
                                    })
                                    .inner;
                                menu.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        self.online,
                                        crate::tr!("Projektmenü"),
                                    )
                                });
                                #[cfg(test)]
                                ui.ctx().data_mut(|data| {
                                    data.insert_temp(
                                        egui::Id::new("test-project-controls"),
                                        (_selector.rect, menu.rect),
                                    )
                                });
                                design::disabled_tooltip(menu, design::offline(self.online))
                                    .on_hover_text(crate::tr!("Projektmenü"));
                            });
                            }
                              ui.add_space(8.0);
                             if collapsed {
                                 for page in [Page::Sessions, Page::Tasks] {
                                     let action_blocked = if page == Page::Sessions {
                                         snapshot.as_deref().and_then(|s| crate::directs::create_blocked(self, s))
                                     } else { None };
                                     let blocked = design::offline(self.online || page.available_offline())
                                         .or_else(|| design::no_project(self.project().is_none()))
                                         .or(action_blocked)
                                         .or(design::no_project(self.settings.project.is_none()));
                                     let label = if page == Page::Tasks { crate::tr!("+ Intent") } else { crate::tr!("+ Chat") };
                                      let icon = if page == Page::Sessions { egui_phosphor::regular::CHAT_CIRCLE } else { egui_phosphor::regular::PLUS };
                                     let add = design::navigation_action_button(ui, icon, label, blocked, true);
                                     #[cfg(test)]
                                     ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-rail-add", page)), (add.rect, add.enabled())));
                                     if add.clicked() {
                                         if page == Page::Tasks { self.new_task(); }
                                         else if let Some(project) = self.settings.project { crate::directs::create(self, project); }
                                     }
                                 }
                             }
                             let selected_page = (self.active_tab == 0).then(|| self.page());
                            let reveal_selected = selected_page.is_some_and(|page| {
                                ui.ctx().data_mut(|data| {
                                    let id = egui::Id::new("sidebar-last-page");
                                    let changed = data.get_temp::<Page>(id) != Some(page);
                                    data.insert_temp(id, page);
                                    changed
                                })
                            });
                             let attention = self.settings.project.and_then(|project|
                                 self.project_overview_attention(snapshot.as_deref(), project));
                            #[cfg(test)]
                            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-overview-navigation-attention"), attention));
                              for page in [
                                  Page::Sessions, Page::Tasks, Page::Overview,
                                   Page::Releases, Page::Synchronization, Page::ProjectActivity,
                               ] {
                                  let release_running = page == Page::Releases && self.online
                                      && self.settings.project.is_some_and(|project| crate::releases::is_running(self, project));
                                     let (mut badges, hint) = if matches!(page, Page::Overview | Page::Sessions)
                                       || !self.online && matches!(page, Page::Tasks | Page::ProjectActivity) {
                                       (Vec::new(), String::new())
                                  } else {
                                     snapshot.as_deref().zip(self.settings.project).map_or_else(
                                         || (Vec::new(), String::new()),
                                           |(s, project)| {
                                               if server_supports(s, factory_protocol::desktop_reads::CAPABILITY) {
                                                  // A paged snapshot cannot supply navigation totals.
                                                  self.navigation_counts.as_ref().filter(|n| n.project_id==project)
                                                      .map_or_else(|| (Vec::new(),if self.desktop_window.as_ref()
                                                          .is_none_or(|(query,_,_,_,_)|query.navigation_project!=Some(project)) {
                                                          crate::tr!("Wird bereits geladen.").into()
                                                      } else {crate::tr!("Für die Menüzähler ist ein Factory-Server-Update erforderlich.").into()}),
                                                          |n| indexed_navigation_badges(n,page))
                                              } else {
                                                  project_navigation_badges_with_archive(
                                                      s, project, page, &self.settings.archived_orchestrator_failures, &self.intent_archive_refs)
                                              }
                                          },
                                     )
                                 };
                                     if page == Page::Sessions {
                                         badges = snapshot.as_deref().zip(self.settings.project).map_or_else(Vec::new,
                                             |(s, project)| crate::directs::navigation_badges(
                                                 s, project, self.online, self.navigation_counts.as_ref()));
                                     }
                                     let blocked = design::offline(self.online || page.available_offline())
                                        .or_else(|| design::no_project(self.project().is_none()));
                                    let row = ui.add_enabled_ui(blocked.is_none(), |ui| {
                                        let selected = selected_page == Some(page) && self.project().is_some();
                                       if collapsed {
                                           let indicator = if page == Page::Overview { attention.map(crate::overview::FactoryAttention::rail_indicator) }
                                               else if page == Page::Sessions { snapshot.as_deref().zip(self.settings.project)
                                                   .and_then(|(s, project)| crate::directs::navigation_indicator(s, project, self.online, self.navigation_counts.as_ref())) }
                                               else if page == Page::Synchronization && blocked.is_none() {
                                                   Some(crate::project_sync_view::rail_indicator(self))
                                               } else if release_running {
                                                   Some(design::RowIndicator::Activity(BLUE, crate::tr!("Release läuft")))
                                               } else { None };
                                            design::navigation_icon(ui, page.icon(), page.title(), selected, &badges, indicator, &hint)
                                       } else if page == Page::Overview {
                                            crate::overview::navigation(ui, selected, attention, self.factory_flow.animations_enabled())
                                        } else if matches!(page, Page::Tasks | Page::Sessions) {
                                             let (indicator, label, action_blocked) = if page == Page::Tasks {
                                                  (None, crate::tr!("+ Intent"), None)
                                             } else {
                                                 let indicator = snapshot.as_deref().zip(self.settings.project)
                                                     .and_then(|(s, project)| crate::directs::navigation_indicator(
                                                         s, project, self.online, self.navigation_counts.as_ref()));
                                                  (indicator, crate::tr!("+ Chat"),
                                                     snapshot.as_deref().and_then(|s| crate::directs::create_blocked(self, s)))
                                             };
                                             let (row, rect) = design::navigation_row_with_trailing_action(
                                                 ui, page.icon(), page.title(), selected, &badges, indicator,
                                                 self.factory_flow.animations_enabled());
                                             let reason = blocked.or(action_blocked)
                                                 .or(design::no_project(self.settings.project.is_none()));
                                               let icon = if page == Page::Sessions { egui_phosphor::regular::CHAT_CIRCLE } else { egui_phosphor::regular::PLUS };
                                              let add = ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui|
                                                   design::navigation_action_button(ui, icon, label, reason, false)).inner;
                                             if add.clicked() {
                                                 if page == Page::Tasks {
                                                     self.new_task();
                                                 } else if let Some(project) = self.settings.project {
                                                     crate::directs::create(self, project);
                                                 }
                                             }
                                             row
                                         } else if page == Page::Synchronization && blocked.is_none() {
                                           crate::project_sync_view::navigation(ui, self, selected)
                                       } else if release_running {
                                           design::navigation_row_with_activity(ui, page.icon(), page.title(), selected,
                                                 self.factory_flow.animations_enabled(), BLUE, crate::tr!("Release läuft"))
                                       } else {
                                           design::navigation_row_with_badges(ui, Some(page.icon()), page.title(), selected, &badges)
                                       }
                                   }).inner;
                                  let row = design::disabled_tooltip(row, blocked);
                                   let row = if hint.is_empty() || collapsed { row } else {
                                      design::InfoTooltip::new(page.title(), "")
                                          .section(crate::tr!("Status"), hint).show(row)
                                  };
                                  #[cfg(test)]
                                  ui.ctx().data_mut(|d| {
                                       d.insert_temp(egui::Id::new(("test-project-navigation", page)), row.rect);
                                       d.insert_temp(egui::Id::new(("test-project-navigation-enabled", page)), row.enabled());
                                      d.insert_temp(egui::Id::new(("test-project-navigation-badges", page)), badges.clone());
                                  });
                                if reveal_selected && selected_page == Some(page) {
                                    row.scroll_to_me(Some(egui::Align::Center));
                                }
                                if row.clicked() {
                                    self.set_page(page);
                                }
                            }
                            ui.add_space(16.0);
                            ui.separator();
                              ui.add_space(10.0);
                               if !collapsed { ui.colored_label(MUTED, "FACTORY"); }
                               for page in [
                                  Page::Infrastructure,
                                  Page::Diagnostics,
                              ] {
                                  let blocked = design::offline(self.online || page.available_offline());
                                  let row = ui.add_enabled_ui(blocked.is_none(), |ui| {
                                     if collapsed { design::navigation_icon(ui, page.icon(), page.title(), selected_page == Some(page), &[], None, "") }
                                     else { design::navigation_row_with_icon(ui, Some(page.icon()), page.title(), selected_page == Some(page), None) }
                                 }).inner;
                                 let row = design::disabled_tooltip(row, blocked);
                                #[cfg(test)]
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(
                                        egui::Id::new(("test-factory-navigation", page)),
                                        row.rect,
                                    )
                                });
                                if reveal_selected && selected_page == Some(page) {
                                    row.scroll_to_me(Some(egui::Align::Center));
                                }
                                if row.clicked() {
                                    self.set_page(page);
                                }
                            }
                              crate::ai_providers::menu(ui, self);
                              if collapsed {
                                  if design::navigation_icon(ui, Page::Settings.icon(), Page::Settings.title(), false, &[], None, "").clicked() {
                                      self.set_page(Page::Settings);
                                  }
                                  let about = design::navigation_icon(ui, egui_phosphor::regular::INFO, crate::tr!("About"), false, &[], None,
                                      concat!("YoloForge GUI ", env!("CARGO_PKG_VERSION")));
                                  #[cfg(test)]
                                  ui.data_mut(|d| d.insert_temp(egui::Id::new("test-sidebar-version"), about.rect));
                                  if about.clicked() { self.dialog = Some(Dialog::About); }
                                  return;
                              }
                             let version = egui::WidgetText::from(RichText::new(
                                concat!("YoloForge GUI ", env!("CARGO_PKG_VERSION")),
                             ).color(ui.visuals().hyperlink_color))
                             .into_galley(ui, None,
                                 ui.available_width() - design::ICON_BUTTON_SIZE - ui.spacing().item_spacing.x,
                                 egui::TextStyle::Body);
                            // Round the available space down so egui's layout rounding
                            // can't introduce overflow. With no spare room, scroll the
                             // footer together with the menu.
                             let used_height = ui.next_widget_position().y - ui.min_rect().top();
                             let footer_height = version.size().y.max(design::ICON_BUTTON_SIZE).round_ui();
                             let extra = (viewport_height - used_height - footer_height)
                                 .floor_ui();
                            if extra > 0.0 {
                                ui.add_space(extra);
                            }
                              ui.horizontal(|ui| {
                                  let blocked = design::offline(self.online || Page::Settings.available_offline());
                                  let settings = design::flat_icon_button(
                                      ui, Page::Settings.icon(), Page::Settings.title(), blocked);
                                  if settings.clicked() {
                                      self.set_page(Page::Settings);
                                  }
                                  let version = ui.link(version).on_hover_text(crate::tr!("About"));
                                  #[cfg(test)]
                                  ui.ctx().data_mut(|d| d.insert_temp(
                                      egui::Id::new("test-sidebar-version"), version.rect,
                                  ));
                                   if version.clicked() {
                                       self.dialog = Some(Dialog::About);
                                   }
                               });
                            });
                        });
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("test-sidebar-viewport"), _menu.inner_rect);
                        d.insert_temp(
                            egui::Id::new("test-sidebar-content-height"), _menu.content_size.y,
                        );
                    });
                });
        #[cfg(test)]
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-sidebar-panel"), _sidebar.response.rect));
        let session_index = self.active_tab.checked_sub(1).filter(|&index| index < self.tabs.len());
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
                    } else { format!("{name}  ›  {}", page.title()) };
                    let breadcrumb = egui::Label::new(RichText::new(breadcrumb)
                        .size(design::PAGE_TITLE_FONT_SIZE)).truncate();
                     let chat_project = project.filter(|_| matches!(page, Page::Overview | Page::Releases)).map(|p| p.id);
                     let no_project = project.is_none();
                     page_header_row(ui, |ui| {
                         if matches!(page, Page::Sessions | Page::Tasks) {
                             let blocked = design::no_project(no_project)
                                 .or_else(|| design::no_project(self.settings.project.is_none()))
                                 .or_else(|| design::offline(self.online || page.available_offline()))
                                 .or_else(|| (page == Page::Sessions).then(||
                                     self.snapshot.as_deref().and_then(|s| crate::directs::create_blocked(self, s))).flatten());
                              let label = if page == Page::Tasks { crate::tr!("Neue Aufgabe") } else { crate::tr!("Neuer Chat") };
                              let icon = if page == Page::Sessions { egui_phosphor::regular::CHAT_CIRCLE } else { egui_phosphor::regular::PLUS };
                              let add = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                  let add = design::navigation_action_button(ui, icon, label, blocked, true);
                                 ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(breadcrumb));
                                 add
                             }).inner;
                             #[cfg(test)]
                             ui.data_mut(|d| d.insert_temp(egui::Id::new(("test-list-header-add", page)), (add.rect, add.enabled())));
                             if add.clicked() {
                                 if page == Page::Tasks { self.new_task(); }
                                 else if let Some(project) = self.settings.project { crate::directs::create(self, project); }
                             }
                         } else if let Some(project) = chat_project {
                              let open = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                 if page == Page::Overview {
                                     let _right = ui.available_rect_before_wrap().right();
                                     let activity = design::opencode_activity_toggle(
                                         ui, !self.settings.hide_overview_session_activity,
                                     );
                                     if activity.clicked() {
                                         self.settings.hide_overview_session_activity =
                                             !self.settings.hide_overview_session_activity;
                                         self.settings_dirty = true;
                                         self.factory_flow.reset_card_positions();
                                     }
                                     #[cfg(test)]
                                     ui.data_mut(|d| {
                                         d.insert_temp(egui::Id::new("test-flow-session-activity"), activity.rect);
                                         d.insert_temp(egui::Id::new("test-flow-right-edge"), _right);
                                     });
                                 }
                                 if page == Page::Releases {
                                     crate::releases::new_release_button(ui, self);
                                 }
                                  let open = design::button(ui, egui::Button::new(format!("{}  {}", egui_phosphor::regular::CHAT_CIRCLE, crate::tr!("Neuer Chat"))),
                                    design::offline(self.online));
                                 if page == Page::Overview {
                                     ui.label(crate::tr!("Fragen oder Probleme?"));
                                 }
                                 if page == Page::Releases {
                                     ui.label(crate::tr!("Release-Script ändern?"));
                                 }
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(breadcrumb));
                                open
                            }).inner;
                            #[cfg(test)]
                             ui.data_mut(|d| d.insert_temp(egui::Id::new("test-header-new-chat"), open.rect));
                            if open.clicked() {
                                 crate::directs::create(self, project);
                            }
                        } else if let Some(project) = self.settings.project.filter(|_| page == Page::Synchronization) {
                            crate::project_agents::refresh_navigation_role(self, ui, project);
                            let open = ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let color = crate::project_agents::navigation_role_working(self, project, "merger")
                                    .then(|| if self.factory_flow.animations_enabled() {
                                        crate::connection_info::pulse_color(ui.ctx(), BLUE)
                                    } else { BLUE });
                                let open = design::status_icon_button(ui, egui_phosphor::regular::PLUGS_CONNECTED,
                                    crate::tr!("Integrator öffnen"), design::offline(self.online), color);
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(breadcrumb));
                                open
                            }).inner;
                            #[cfg(test)]
                            ui.data_mut(|d| d.insert_temp(egui::Id::new("test-header-integrator"), open.rect));
                            if open.clicked() {
                                if let Some(integration) = crate::project_sync_view::state(self, project)
                                    .and_then(|state| state.integration.check.as_ref()).map(|check| check.integration) {
                                    crate::project_merger_view::open_validation(self, project, integration);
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
            use factory_protocol::desktop_reads::{Bucket,ViewQuery};
            self.retain_indexed_contexts();
            let mut query=ViewQuery { project:self.settings.project,navigation_project:self.settings.project,
                overview_project:self.settings.project,..Default::default() };
            if let Some(tab)=self.active_tab.checked_sub(1).and_then(|i|self.tabs.get(i)) {
                if tab.merger && tab.awaiting_session {
                    query.view="metadata".into();
                } else {
                    query.view="intent".into();
                    query.intent=tab.intent;
                    if let Some(direct)=tab.direct_id {
                        query.direct=Some(direct);
                        query.project=Some(tab.project);
                    } else {
                        query.session=Some(tab.root);
                    }
                }
            } else {
                query.view=match self.page() {
                    Page::Tasks=>"tasks",
                    Page::Overview if query.project.is_some()=>"overview",
                    Page::Infrastructure=>"infrastructure",
                    Page::Sessions|Page::Orchestrator|Page::Reviewer|
                        Page::Supervisor|Page::Memorizer|Page::Merger=>"sessions",
                    _=>"metadata",
                }.into();
                if matches!(query.view.as_str(),"tasks"|"sessions") { query.q=self.query.clone(); }
                if query.view=="tasks" {
                    query.bucket=match self.task_filter { 1=>Bucket::Draft,2=>Bucket::Archive,_=>Bucket::Active };
                }
                if query.view=="sessions" {
                    query.closed=self.sessions_closed;
                    query.archived=self.settings.archived_orchestrator_failures.iter().copied().collect();
                    query.role=session_query_role(self.page()).into();
                }
            }
            self.backend.set_desktop_scope(query);
        }
        drop(chrome);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::from_rgb(22, 25, 31))
                    .inner_margin(if (session_visible && self.online)
                        || (!session_visible && self.page() == Page::Overview) { 0 } else { 24 }),
            )
            .show(ctx, |ui| {
                let _span = crate::render_profile::Span::new("shell.body");
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-page-content"), ui.max_rect()));
                #[cfg(test)]
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-view-loading"), false));
                if self.active_tab != 0 || !self.online || self.page() != Page::Overview || self.snapshot.is_none() {
                    self.factory_flow.reset_card_positions();
                }
                if self.active_tab == 0 {
                    crate::view_background::paint(ui, if self.available_projects().is_empty() && !self.page().global() {
                        Page::Overview
                    } else { self.page() });
                }
                if self.active_tab == 0 && self.snapshot.is_some() && !self.page().global() && self.available_projects().is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.label(egui::RichText::new(crate::tr!("Noch kein Projekt angelegt")).size(24.0).color(MUTED));
                    });
                    return;
                }
                if self.active_tab == 0 && self.page() == Page::Synchronization && self.settings.project.is_some() {
                    crate::project_sync_view::show(ui, self);
                    return;
                }
                if self.active_tab == 0 && self.page() == Page::Overview && !self.online && self.connecting && self.error.is_none() {
                    crate::overview::show_loading(ui);
                    return;
                }
                if self.connecting && self.error.is_none() && self.snapshot.is_none() && self.page()!=Page::Diagnostics {
                    use crate::skeleton::{self, Kind};
                    skeleton::show(ui, if session_visible { Kind::Conversation } else { skeleton::for_page(self.page()) });
                    return;
                }
                if !self.online && self.page() != Page::Diagnostics {
                    crate::offline::show(ui, self);
                    return;
                }
                // The old snapshot remains useful for global navigation, but must
                // never be rendered as the newly selected project's content.
                if self.online && self.active_tab==0 && matches!(self.page(),Page::Overview|Page::Infrastructure)
                    && self.snapshot.as_ref().is_some_and(|s| crate::model::server_supports(
                        s, factory_protocol::desktop_reads::CAPABILITY)
                        && (self.backend.is_connected() || self.desktop_window.is_some()
                            || crate::model::server_supports(s, factory_protocol::desktop_reads::SCROLL_CAPABILITY)))
                    && self.desktop_window.as_ref().is_none_or(|(query, ..)|
                        !self.backend.desktop_scope_is_current(query))
                {
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-view-loading"), true));
                    if self.page()==Page::Overview {
                        crate::overview::show_loading(ui);
                        return;
                    }
                    use crate::skeleton::{self, Kind};
                    skeleton::show(ui, if session_visible { Kind::Conversation } else { skeleton::for_page(self.page()) });
                    return;
                }
                if self.active_tab > 0 {
                    self.session_tab(ui);
                    return;
                }
                if self.page() == Page::Releases && self.settings.project.is_some() {
                    crate::releases::show(ui, self);
                    return;
                }
                if self.page() == Page::Infrastructure {
                    crate::infrastructure::show(ui, self);
                    return;
                }
                if self.snapshot.is_none() && self.page() != Page::Diagnostics {
                    ui.vertical_centered(|ui| {
                        ui.add_space(80.0);
                        ui.heading(crate::tr!("Deine Factory im Blick"));
                        ui.label(crate::tr!("Mit einem Server verbinden oder eine lokale Factory starten."));
                        if ui.button(crate::tr!("Verbindung einrichten …")).clicked() {
                            self.dialog = Some(Dialog::Onboarding);
                        }
                    });
                    return;
                }
                if !self.page().global() && self.settings.project.is_none() {
                    ui.heading(crate::tr!("Projekt auswählen"));
                    return;
                }
                match self.page() {
                      Page::Tasks => self.tasks(ui),
                     Page::Releases => {},
                     Page::Synchronization => {},
                    Page::ProjectActivity => crate::project_agents::show(self, ui),
                    Page::Sessions | Page::Orchestrator | Page::Reviewer | Page::Supervisor | Page::Memorizer | Page::Merger => {
                        self.session_list(ui, self.page())
                    }
                    Page::Diagnostics => self.diagnostics(ui),
                    Page::Settings => {}
                    Page::Overview => crate::overview::show(ui, self),
                    Page::Infrastructure => {}
                }
            });
    }
}
