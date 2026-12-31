use super::*;

impl SessionPromptFooter {
    pub(crate) const ROW_HEIGHT: f32 = 36.0;

    pub(super) const ACTION_GAP: f32 = 12.0;

    fn show_details(&self, ui: &mut egui::Ui) {
        if !self.details.is_empty() {
            ui.add(
                egui::Label::new(egui::RichText::new(&self.details).monospace().color(MUTED))
                    .truncate()
                    .show_tooltip_when_elided(false),
            )
            .on_hover_text(&self.details);
        }
    }

    pub(super) fn row(
        &mut self,
        ui: &mut egui::Ui,
        submit: Option<(&str, Option<&str>)>,
    ) -> Option<egui::Response> {
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), Self::ROW_HEIGHT),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                let gap = ui.spacing().item_spacing.x.max(Self::ACTION_GAP);
                if self.offer_delivery {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let menu = design::accent_button(
                        ui,
                        egui::Button::new(egui_phosphor::regular::CARET_DOWN).corner_radius(
                            egui::CornerRadius {
                                nw: 0,
                                sw: 0,
                                ne: 4,
                                se: 4,
                            },
                        ),
                        submit.and_then(|(_, blocked)| blocked),
                        BLUE.gamma_multiply(0.7),
                    );
                    menu.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            menu.enabled(),
                            crate::tr!("Zustellaktion"),
                        )
                    });
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(egui::Id::new("test-session-delivery-menu"), menu.rect)
                    });
                    egui::Popup::menu(&menu).show(|ui| {
                        for (mode, label) in prompt_delivery_choices() {
                            if self.intent_delivery && mode == PromptDelivery::Queue {
                                continue;
                            }
                            let label = if self.intent_delivery && mode == PromptDelivery::Interrupt
                            {
                                crate::tr!("Unterbrechen und sofort senden")
                            } else {
                                label
                            };
                            let response = ui.button(label);
                            #[cfg(test)]
                            ui.ctx().data_mut(|d| {
                                d.insert_temp(
                                    egui::Id::new(("test-session-delivery-choice", mode as u8)),
                                    response.rect,
                                )
                            });
                            if response.clicked() {
                                self.delivery = Some(mode);
                                ui.close();
                            }
                        }
                    });
                    menu.on_hover_text(crate::tr!("Zustellaktion"));
                }
                // egui advances the cursor with the spacing active during allocation.
                // Keep the split button joined, but reserve the gap after its main half.
                ui.spacing_mut().item_spacing.x = gap;
                let response = submit.map(|(label, blocked)| {
                    design::accent_button(
                        ui,
                        if self.offer_delivery {
                            egui::Button::new(label).corner_radius(egui::CornerRadius {
                                nw: 4,
                                sw: 4,
                                ne: 0,
                                se: 0,
                            })
                        } else {
                            egui::Button::new(label)
                        },
                        blocked,
                        BLUE.gamma_multiply(0.7),
                    )
                });
                if submit.is_some() {
                    if let Some((_root, blocked)) = self.discussion {
                        for (label, action) in [
                            (crate::tr!("Abschließen"), DiscussionAction::Close),
                            (crate::tr!("Umsetzen"), DiscussionAction::Implement),
                        ] {
                            let button = design::button(ui, egui::Button::new(label), blocked);
                            #[cfg(test)]
                            ui.data_mut(|d| {
                                d.insert_temp(
                                    egui::Id::new((
                                        "test-discussion-footer-action",
                                        _root,
                                        matches!(action, DiscussionAction::Implement),
                                    )),
                                    (button.rect, button.enabled()),
                                )
                            });
                            if button.clicked() {
                                self.discussion_action = Some(action);
                            }
                        }
                    }
                    if self.offer_attachments {
                        let attachments = design::icon_button(
                            ui,
                            egui_phosphor::regular::PAPERCLIP,
                            if self.question_images {
                                crate::tr!("Bilder hinzufügen")
                            } else {
                                crate::tr!("Bilder und Dateien hinzufügen")
                            },
                            if self.question_images {
                                self.question_images_blocked
                            } else {
                                submit.and_then(|(_, blocked)| blocked)
                            },
                        );
                        #[cfg(test)]
                        ui.data_mut(|d| {
                            d.insert_temp(
                                egui::Id::new("test-session-attachments"),
                                attachments.rect,
                            )
                        });
                        self.pick_attachments = attachments.clicked();
                    }
                }
                if let Some(root) = self.navigation_root {
                    crate::conversation::navigation_controls(ui, root);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    if self.interrupt_hint {
                        ui.label(
                            egui::RichText::new(crate::tr!("esc nochmal drücken für Abbruch"))
                                .monospace()
                                .color(crate::app::PURPLE),
                        );
                        self.show_details(ui);
                        return;
                    }
                    self.indicator = Some(
                        crate::conversation::WorkingIndicator::reserve(ui)
                            .with_offline(self.runner_offline),
                    );
                    if self.status.is_some() || self.sync_status.is_some() {
                        let mut details = egui::text::LayoutJob::default();
                        let font_id = egui::TextStyle::Monospace.resolve(ui.style());
                        if let Some((label, color)) = &self.status {
                            details.append(
                                label,
                                0.,
                                egui::TextFormat {
                                    font_id: font_id.clone(),
                                    color: *color,
                                    ..Default::default()
                                },
                            );
                        }
                        if let Some((label, color)) = &self.sync_status {
                            if !details.text.is_empty() {
                                details.append(
                                    " · ",
                                    0.,
                                    egui::TextFormat {
                                        font_id: font_id.clone(),
                                        color: MUTED,
                                        ..Default::default()
                                    },
                                );
                            }
                            details.append(
                                label,
                                0.,
                                egui::TextFormat {
                                    font_id: font_id.clone(),
                                    color: *color,
                                    ..Default::default()
                                },
                            );
                        }
                        if !self.details.is_empty() {
                            details.append(
                                &format!(" · {}", self.details),
                                0.,
                                egui::TextFormat {
                                    font_id,
                                    color: MUTED,
                                    ..Default::default()
                                },
                            );
                        }
                        let tooltip = details.text.clone();
                        ui.add(
                            egui::Label::new(details)
                                .truncate()
                                .show_tooltip_when_elided(false),
                        )
                        .on_hover_text(tooltip);
                    } else {
                        self.show_details(ui);
                    }
                });
                response
            },
        )
        .inner
    }

    pub(crate) fn ensure_visible(&mut self, ui: &mut egui::Ui) {
        if self.indicator.is_none() && !self.interrupt_hint {
            egui::Frame::new()
                .inner_margin(crate::conversation::SURFACE_INSET)
                .show(ui, |ui| self.row(ui, None));
        }
    }

    pub(crate) fn paint(self, active: bool) {
        if let Some(indicator) = self.indicator {
            indicator.paint(active);
        }
    }
}

pub(crate) fn prompt_delivery_choices() -> [(PromptDelivery, &'static str); 3] {
    [
        (PromptDelivery::Queue, crate::tr!("Nach Abschluss senden")),
        (
            PromptDelivery::Steer,
            crate::tr!("Beim nächsten Schritt senden"),
        ),
        (
            PromptDelivery::Interrupt,
            crate::tr!("Unterbrechen und senden"),
        ),
    ]
}

pub(super) fn session_delivery_shortcut(ui: &mut egui::Ui) -> Option<PromptDelivery> {
    ui.input_mut(|input| {
        let mut delivery = None;
        input.events.retain(|event| {
            if let egui::Event::Key {
                key: egui::Key::Enter,
                pressed: true,
                repeat,
                modifiers,
                ..
            } = event
            {
                if modifiers.ctrl && !modifiers.shift && !modifiers.mac_cmd {
                    if !repeat {
                        delivery = Some(if modifiers.alt {
                            PromptDelivery::Interrupt
                        } else {
                            PromptDelivery::Steer
                        });
                    }
                    return false;
                }
            }
            true
        });
        delivery
    })
}

pub(crate) fn waiting_session_prompt(
    ui: &mut egui::Ui,
    root: CommandId,
    footer: &mut SessionPromptFooter,
    blocked: &'static str,
) {
    session_prompt_bar(ui, root, footer, Some(blocked), |ui| {
        ui.add_enabled_ui(false, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            design::task_prompt_with_history(ui, &mut String::new(), 3, &[]);
        });
        false
    });
}

pub(crate) fn session_prompt_bar<T>(
    ui: &mut egui::Ui,
    root: CommandId,
    footer: &mut SessionPromptFooter,
    blocked: Option<&'static str>,
    editor: impl FnOnce(&mut egui::Ui) -> T,
) -> (T, egui::Response) {
    session_prompt_bar_with_action(ui, root, footer, crate::tr!("Senden"), blocked, editor)
}

#[cfg(test)]
#[path = "../../tests/unit/dialogs/navigation_menus.rs"]
mod navigation_menus;

pub(super) fn session_prompt_bar_with_action<T>(
    ui: &mut egui::Ui,
    root: CommandId,
    footer: &mut SessionPromptFooter,
    label: &str,
    blocked: Option<&'static str>,
    editor: impl FnOnce(&mut egui::Ui) -> T,
) -> (T, egui::Response) {
    let editor_height = (ui.ctx().content_rect().height() * 0.35).clamp(100.0, 280.0);
    let (enter, submit) = egui::Frame::new()
        .inner_margin(crate::conversation::SURFACE_INSET)
        .show(ui, |ui| {
            let enter = egui::ScrollArea::vertical()
                .id_salt(("session-prompt-editor", root))
                .max_height(editor_height)
                // Measure against the editor budget rather than the bottom panel's cached height.
                .min_scrolled_height(editor_height)
                .auto_shrink([false, true])
                .show(ui, editor)
                .inner;
            let submit = footer.row(ui, Some((label, blocked))).unwrap();
            (enter, submit)
        })
        .inner;
    #[cfg(test)]
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            egui::Id::new(("test-session-prompt-submit", root)),
            submit.rect,
        );
        d.insert_temp(
            egui::Id::new(("test-session-prompt-enabled", root)),
            submit.enabled(),
        );
    });
    (enter, submit)
}
