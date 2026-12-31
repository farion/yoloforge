use super::*;

impl FactoryPane {
    pub(super) fn provider_picker(&mut self, ui: &mut egui::Ui) -> egui::Response {
        let count = Provider::available().count() as f32;
        let row_spacing = 2.0;
        let rows_height = count * (design::PICKER_ROW_HEIGHT + row_spacing);
        let viewport = ui.ctx().content_rect();
        let anchor = ui.cursor().top();
        let room = (anchor - viewport.top())
            .max(viewport.bottom() - anchor - ui.spacing().interact_size.y);
        egui::ComboBox::from_id_salt("add-model-provider")
            .selected_text(self.provider.label())
            .width(ui.available_width().min(260.0))
            .height(rows_height.min((room - 24.0).max(design::PICKER_ROW_HEIGHT)))
            .show_ui(ui, |ui| {
                ui.spacing_mut().item_spacing.y = row_spacing;
                for provider in Provider::available() {
                    if design::picker_row(ui, provider.label(), provider == self.provider).clicked()
                    {
                        if provider != self.provider {
                            self.api_key.clear();
                            self.endpoint.clear();
                        }
                        self.provider = provider;
                        ui.close();
                    }
                }
            })
            .response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
    }

    pub(super) fn show_key_dialog(&mut self, ctx: &egui::Context, app: &mut App) {
        let claude = self.provider == Provider::ClaudeAgent;
        if claude {
            self.refresh_claude_runners(app);
        }
        let provider = match self.provider {
            Provider::Key(provider) => Some(provider),
            Provider::OpenCodeFree | Provider::ClaudeAgent => None,
            _ if self.editing_access.is_some() => None,
            _ => return,
        };
        let mut close = false;
        let response = egui::Modal::new(egui::Id::new("key-model-access"))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING))
            .show(ctx, |ui| {
                let size = design::dialog_content_size(ctx.content_rect().size());
                ui.set_width(size.x.min(440.0));
                let max_bottom = ui.cursor().top() + size.y;
                let title = if self.editing_claude { crate::tr!("Claude-Agent-Zugang bearbeiten").to_owned() }
                    else if self.editing_access.is_some() { crate::tr!("{} bearbeiten", self.provider.label()) }
                    else { crate::tr!("{} hinzufügen", self.provider.label()) };
                close = design::dialog_header(ui, &title).clicked();
                ui.separator();
                let pending = self.key_request.is_some() || self.claude_save.is_some();
                let max_height = design::settings_body_height(ui, max_bottom).max(24.0);
                let body = egui::ScrollArea::vertical().id_salt("provider-fields")
                    .max_height(max_height).auto_shrink([false, true]).show(ui, |ui| {
                    design::action_scope(ui, design::saving(pending), |ui| {
                    design::settings_field(ui, "Name", |ui| {
                        let input = ui.add(design::singleline(&mut self.name)
                            .hint_text(design::input_hint(crate::tr!("z. B. Arbeit")))
                            .desired_width(f32::INFINITY));
                         if std::mem::take(&mut self.focus_name) {
                             input.request_focus();
                         }
                         #[cfg(test)]
                         ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-provider-form-name"), input.rect));
                    });
                     if provider.and_then(KeyModelProvider::endpoint_env).is_some() {
                         let example = if provider == Some(KeyModelProvider::Ollama) {
                            "http://localhost:11434"
                        } else {
                            "http://litellm:4000"
                        };
                        design::settings_field(ui, crate::tr!("Server-URL"), |ui| {
                            ui.add(design::singleline(&mut self.endpoint)
                                .hint_text(design::input_hint(if self.editing_access.is_some() {
                                    crate::tr!("Leer lassen, um die gespeicherte Server-URL zu behalten")
                                } else { example }))
                                .desired_width(f32::INFINITY));
                            ui.label(egui::RichText::new(crate::tr!("Die URL muss vom Factory-Server erreichbar sein.")).color(MUTED));
                        });
                    }
                     if let Some(provider) = provider {
                         let key_label = if provider.key_optional() {
                             crate::tr!("API-Schlüssel (optional)")
                         } else {
                             crate::tr!("API-Schlüssel")
                         };
                         design::settings_field(ui, key_label, |ui| {
                             ui.add(design::singleline(&mut self.api_key)
                                 .password(true)
                                  .hint_text(design::input_hint(if self.editing_access.is_some() {
                                      crate::tr!("Leer lassen, um den gespeicherten Schlüssel zu behalten")
                                  } else { crate::tr!("API-Schlüssel einfügen") }))
                                 .desired_width(f32::INFINITY));
                             if provider == KeyModelProvider::Gemini {
                                 let link = ui.hyperlink_to(crate::tr!("Schlüssel in Google AI Studio erstellen"), "https://aistudio.google.com/apikey");
                                 design::action_tooltip(ui, link, None);
                             } else if provider == KeyModelProvider::OpenCodeConsole {
                                 let link = ui.hyperlink_to(crate::tr!("API-Schlüssel in der OpenCode Console erstellen"), "https://opencode.ai/console");
                                 design::action_tooltip(ui, link, None);
                                 ui.colored_label(MUTED, crate::tr!("Die Nutzung wird über das Guthaben in der OpenCode Console abgerechnet."));
                             }
                         });
                      } else if claude {
                          let explanation = ui.add(egui::Label::new(crate::tr!("Claude braucht Zugriff auf deine bestehende Claude-Code-Anmeldung. Wähle aus, wer sie verwenden darf. Alle ausgewählten Dienste nutzen dein Claude-Abo.")).wrap());
                          #[cfg(not(test))]
                          let _ = explanation;
                          #[cfg(test)]
                          ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-claude-explanation"), explanation.rect));
                          ui.add_space(8.0);
                          let login = crate::claude_consent::login_dir();
                          let rows = crate::claude_consent::rows(app, self.claude_options.value.as_ref(), login.as_deref());
                          self.claude_consent.show(ui, &rows);
                          if let Some(saving) = &self.claude_save {
                              ui.add(egui::Label::new(if !app.online {
                                  crate::tr!("Wartet auf Verbindung zu dieser Factory.")
                              } else if !saving.runners.is_empty() {
                                  crate::tr!("Claude-Freigaben werden gespeichert …")
                              } else {
                                  crate::tr!("Modelle werden geladen …")
                              }).wrap());
                          }
                          if let Some(error) = &self.claude_options.error {
                              ui.colored_label(RED, error);
                          } else if self.claude_options.value.is_none() {
                              ui.colored_label(MUTED, crate::tr!("Factory und Runner werden geladen …"));
                          }
                          let link = ui.hyperlink_to(crate::tr!("Anleitung: Claude Agent einrichten"), CLAUDE_AGENT_GUIDE);
                          design::action_tooltip(ui, link, None);
                       } else if matches!(self.provider, Provider::ChatGpt | Provider::Copilot) {
                           ui.add(egui::Label::new(crate::tr!("Dieser Zugang verwendet eine Kontoanmeldung, keinen API-Schlüssel. Melde dich erneut mit dem bisherigen Konto an. Für ein anderes Konto lege einen eigenen Zugang an.")).wrap());
                           let blocked = design::offline(app.online).or(design::saving(pending))
                               .or(oauth_pending(app, self.editing_access.as_deref()))
                               .or((!app.access.as_ref().is_some_and(|access| access.role == DeviceRole::Admin))
                                   .then_some(crate::tr!("Ein Admin-Zugang ist erforderlich.")));
                           let login = design::button(ui, egui::Button::new(crate::tr!("Erneut anmelden")), blocked);
                           #[cfg(test)]
                           ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-provider-reauth"), (login.rect, login.enabled())));
                           if login.clicked() {
                               if let Some(access) = &self.editing_access {
                                   let begin = ephemeral(app, "POST", oauth_path(access), Value::Null);
                                   self.login = Some(Login {
                                       access: access.clone(), begin, prompt: None, code: String::new(),
                                       finish: None, cancelling: false, checking: false,
                                   });
                               }
                           }
                       } else if self.editing_access.is_none() {
                          ui.colored_label(MUTED, crate::tr!("Keine Anmeldung und kein API-Schlüssel nötig. Manche Modelle speichern Eingaben zur Modellverbesserung."));
                     }
                    });
                    let name = self.name.trim();
                    let duplicate = app.models.factory.value.as_ref().is_some_and(|settings| {
                        settings.accesses.iter().any(|a| self.editing_access.as_deref() != Some(a.id.as_str())
                            && !(claude && a.id == CLAUDE_AGENT_ACCESS)
                            && a.name.trim().to_lowercase() == name.to_lowercase())
                    });
                    if duplicate {
                        ui.colored_label(RED, crate::tr!("Dieser Name ist bereits vergeben."));
                    }
                    duplicate
                });
                #[cfg(test)]
                ctx.data_mut(|d| {
                    let mut visible = body.inner_rect;
                    visible.set_height(visible.height().min(body.content_size.y));
                    d.insert_temp(egui::Id::new("test-provider-form-body"), visible);
                });
                let name = self.name.trim();
                let key = self.api_key.trim();
                let endpoint = self.endpoint.trim();
                let login = crate::claude_consent::login_dir();
                let rows = crate::claude_consent::rows(app, self.claude_options.value.as_ref(), login.as_deref());
                let claude_can_save = self.claude_source().is_some() || rows.iter().any(|row| row.granted)
                    || !self.claude_consent.selected(&rows).is_empty();
                let blocked = design::offline(app.online).or(design::saving(pending)).or(name_blocked(name, body.inner))
                    .or((!app.access.as_ref().is_some_and(|access| access.role == DeviceRole::Admin))
                        .then_some(crate::tr!("Ein Admin-Zugang ist erforderlich.")))
                    .or((claude && app.local_runners_busy).then_some(crate::tr!("Lokale Runner werden bereits verwaltet.")))
                    .or((claude && !claude_can_save).then_some(crate::tr!("Wähle eine mögliche lokale Freigabe oder richte Claude auf einem Runner ein.")))
                    .or((self.editing_access.is_none() && provider.is_some_and(|p| !p.key_optional()) && key.is_empty()).then_some(crate::tr!("Gib den API-Schlüssel ein.")))
                    .or((!endpoint.is_empty() && !endpoint.starts_with("https://") && !endpoint.starts_with("http://"))
                        .then_some(crate::tr!("Der Endpunkt muss mit http:// oder https:// beginnen.")))
                    .or((key.len() > 4096 || !key.bytes().all(|b| b.is_ascii_graphic())).then_some(crate::tr!("Prüfe das Format des API-Schlüssels.")));
                ui.separator();
                let bottom = ui.cursor().top();
                let (save, cancel) = design::settings_footer(ui, bottom, |ui| {
                    let save = design::settings_save_button(ui, blocked);
                    #[cfg(test)]
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-provider-form-save"), (save.rect, save.enabled())));
                    let cancel = design::button(ui, egui::Button::new(crate::tr!("Abbrechen")), design::saving(pending));
                    #[cfg(test)]
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new("test-provider-form-cancel"), cancel.rect));
                    if pending {
                        ui.spinner().on_hover_text(if self.claude_save.as_ref().is_some_and(|saving| !saving.runners.is_empty()) {
                            crate::tr!("Claude-Freigaben werden gespeichert …")
                        } else if provider.is_some() {
                            crate::tr!("API-Schlüssel wird geprüft …")
                        } else {
                            crate::tr!("Modelle werden geladen …")
                        });
                    }
                    (save.clicked(), cancel.clicked())
                });
                close |= cancel;
                if save && !close {
                    if claude {
                        if let Err(error) = self.begin_claude_save(app) {
                            app.notice_error(format!("{error:#}"));
                        }
                        return;
                    }
                    if let Some((path, payload)) = self.edit_request() {
                        self.key_request = Some(ephemeral(app, "PUT", path, payload));
                        return;
                    }
                    let (_, path) = self.provider.new_access();
                    let payload = if let Some(provider) = provider {
                        let url = (provider.endpoint_env().is_some() && !endpoint.is_empty()).then_some(endpoint);
                        json!({"name":name,"key":key,"url":url})
                    } else {
                        json!({"name":name})
                    };
                    self.key_request = Some(ephemeral(app, "POST", path, payload));
                }
            });
        // Closing the window never cancels a consent operation already being applied.
        if close || response.should_close() {
            self.naming = false;
        }
    }
}
