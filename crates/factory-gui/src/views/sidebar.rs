use super::*;

impl App {
    pub(super) fn draw_sidebar(&mut self, ctx: &egui::Context, snapshot: Option<&Snapshot>) {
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
                                 let selector = crate::project_logo::rail_picker(ui, self.project());
                                 design::rail_popup(&selector).show(|ui| {
                                         egui::ScrollArea::vertical().max_height((ui.ctx().content_rect().height() - 32.0).max(0.0))
                                             .show(ui, |ui| {
                                                 crate::project_logo::rail_picker_options(ui, self.available_projects(), &mut selected_project,
                                                     |project| self.project_overview_attention(snapshot, project),
                                                     self.factory_flow.animations_enabled());
                                                 if selected_project != self.settings.project { self.select_project(selected_project); }
                                                 let _separator = ui.separator();
                                                 #[cfg(test)]
                                                 ui.data_mut(|d| d.insert_temp(egui::Id::new("test-project-menu-separator"), _separator.rect));
                                                 ui.add_enabled_ui(self.online, |ui| self.project_menu(ui));
                                             });
                                         #[cfg(test)]
                                         ui.data_mut(|d| d.insert_temp(egui::Id::new("test-rail-project-popup"), ui.min_rect()));
                                 });
                                 #[cfg(test)]
                                 ui.data_mut(|d| {
                                     d.remove::<(egui::Rect, egui::Rect)>(egui::Id::new("test-project-controls"));
                                     d.insert_temp(egui::Id::new("test-project-selector"), selector.rect);
                                 });
                            } else {
                            ui.horizontal(|ui| {
                                let width =
                                     (ui.available_width() - design::RAIL_BUTTON_SIZE.x - ui.spacing().item_spacing.x)
                                        .max(60.0);
                                let _selector = crate::project_logo::project_picker(
                                     ui, width, self.available_projects(), &mut selected_project,
                                     |project| self.project_overview_attention(snapshot, project),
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
                                         snapshot.and_then(|s| crate::directs::create_blocked(self, s))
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
                                 self.project_overview_attention(snapshot, project));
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
                                     snapshot.zip(self.settings.project).map_or_else(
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
                                         badges = snapshot.zip(self.settings.project).map_or_else(Vec::new,
                                             |(s, project)| crate::directs::navigation_badges(
                                                 s, project, self.online, self.navigation_counts.as_ref()));
                                     }
                                     let blocked = design::offline(self.online || page.available_offline())
                                        .or_else(|| design::no_project(self.project().is_none()));
                                    let row = ui.add_enabled_ui(blocked.is_none(), |ui| {
                                        let selected = selected_page == Some(page) && self.project().is_some();
                                       if collapsed {
                                           let indicator = if page == Page::Overview { attention.map(crate::overview::FactoryAttention::rail_indicator) }
                                               else if page == Page::Sessions { snapshot.zip(self.settings.project)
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
                                                 let indicator = snapshot.zip(self.settings.project)
                                                     .and_then(|(s, project)| crate::directs::navigation_indicator(
                                                         s, project, self.online, self.navigation_counts.as_ref()));
                                                  (indicator, crate::tr!("+ Chat"),
                                                     snapshot.and_then(|s| crate::directs::create_blocked(self, s)))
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
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::new("test-sidebar-panel"), _sidebar.response.rect)
        });
    }
}
