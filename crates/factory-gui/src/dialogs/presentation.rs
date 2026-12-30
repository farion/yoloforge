use super::*;

impl Dialog {
    pub fn project_settings(project: ProjectId) -> Self {
        Self::ProjectSettings(Box::new(crate::project_settings::ProjectSettings::new(
            project,
        )))
    }

    pub(crate) fn persist_drafts(&self, app: &mut App) {
        match self {
            Self::Task(task) => task.persist(app),
            Self::Form(form) => form.persist(app),
            Self::ProjectSettings(settings) => settings.persist(app),
            _ => {}
        }
    }

    pub fn connection(server: String) -> Self {
        Self::Connection {
            server,
            token: String::new(),
        }
    }

    pub fn task(server: String, project: ProjectId, ticket: Option<&Ticket>) -> Self {
        Self::Task(Box::new(TaskDialog {
            direct_action: None,
            direct_conversion: None,
            advanced: false,
            local_task: None,
            local_done: false,
            session_prompt: false,
            read_only: false,
            payloads_complete: true,
            id: RequestId::new(),
            image_keys: vec![],
            preparing_attachments: BTreeMap::new(),
            focused: false,
            draft: TaskDraft {
                reasoning: Default::default(),
                base: None,
                queue_resolution: None,
                edit_token: None,
                server,
                project,
                ticket: ticket.map(|t| t.id),
                revision: ticket.map_or(Revision(0), |t| t.revision),
                prompt: ticket.map_or_else(String::new, |t| {
                    t.prompt.clone().unwrap_or_else(|| t.description.clone())
                }),
                images: ticket.map_or_else(Vec::new, |t| t.images.clone()),
                files: ticket.map_or_else(Vec::new, |t| t.files.clone()),
                requested_session: ticket.and_then(|t| t.requested_session),
                requested_runner: ticket.and_then(|t| t.requested_runner),
                include_project_knowledge: ticket.is_none(),
                grill_me: None,
                local_mcps: None,
                implementer: None,
                model_loaded: false,
            },
            dirty: false,
            restoring_draft: false,
            error: None,
            request: None,
            delete_confirmation: None,
            submit_action: TaskSubmitAction::Queue,
            mcp_check: None,
            mcp_prompt_check: None,
            keep_queued: false,
            history: TaskHistory::default(),
            model: Default::default(),
        }))
    }

    pub fn task_read_only(
        server: String,
        project: ProjectId,
        ticket: &Ticket,
        complete: bool,
    ) -> Self {
        let mut dialog = Self::task(server, project, Some(ticket));
        if let Self::Task(task) = &mut dialog {
            task.read_only = true;
            task.payloads_complete = complete;
        }
        dialog
    }

    pub fn form(title: &str, help: &str, method: &str, path: String, body: Value) -> Self {
        Self::Form(FormDialog {
            settings_baseline: None,
            draft_delete: None,
            id: RequestId::new(),
            title: title.into(),
            help: help.into(),
            method: method.into(),
            path,
            body,
            request: None,
            error: None,
            folder_picker: None,
            logo_picker: Default::default(),
        })
    }

    pub fn read(title: String, request: u64, path: String) -> Self {
        Self::Read {
            title,
            request,
            path,
        }
    }

    pub(crate) fn local_copy(project: ProjectId) -> Self {
        Self::LocalCopy { project, confirm_remove: false }
    }

    pub fn show(&mut self, ctx: &egui::Context, app: &mut App) -> bool {
        if matches!(self, Self::ConnectionInfo) && !app.connection_active() {
            *self = Self::Onboarding;
        }
        if matches!(self, Self::About) {
            return show_about(ctx);
        }
        if let Self::TaskQueue(task) = self {
            if task.queue_from_list(app) {
                return true;
            }
            design::window_loading_overlay(ctx, egui::Id::new(("factory-task-queue-loading", task.id)),
                crate::tr!("Der Intent wird eingereiht."));
            return false;
        }
        if let Self::TaskEditing { id, request, enqueue } = self {
            if !app.in_flight.contains(request) {
                return true;
            }
            design::window_loading_overlay(ctx, egui::Id::new(("factory-task-edit-loading", *id)),
                if *enqueue { crate::tr!("Der Intent wird eingereiht.") }
                else { crate::tr!("Der Intent wird zur Bearbeitung geladen.") });
            return false;
        }
        if let Self::Task(task) = self {
            if task.restoring_draft && !task.restore_local_draft(app) {
                design::window_loading_overlay(ctx, egui::Id::new(("task-restore", task.id)),
                    crate::tr!("Der Intent wird zur Bearbeitung geladen."));
                return false;
            }
            if task.poll_mcp_submission(app) {
                design::window_loading_overlay(ctx, egui::Id::new(("task-mcp-check", task.id)),
                    crate::tr!("MCPs werden geladen …"));
                return false;
            }
            if let Some(confirmation) = &mut task.delete_confirmation {
                if confirmation.show(ctx, app) {
                    let Self::Form(form) = confirmation.as_ref() else { unreachable!() };
                    let submitted = form.request.is_some_and(|id| {
                        app.settings.pending.iter().any(|r| r.id == id)
                            || app.responses.get(&id).is_some_and(Result::is_ok)
                    });
                    task.delete_confirmation = None;
                    return submitted;
                }
                return false;
            }
            task.restore_submission(app);
            if !task.read_only
                && (task.local_done || task.request.is_some_and(|id| app.responses.get(&id).is_some_and(Result::is_ok)))
            {
                if matches!(task.submit_action, TaskSubmitAction::QueueAndNew | TaskSubmitAction::SaveDraftAndNew) {
                    // A new ID isolates late attachments and gives the fresh prompt focus.
                    *self = Self::task(task.draft.server.clone(), task.draft.project, None);
                } else {
                    return true;
                }
            }
        }
        let mut close = false;
        let viewport = ctx.content_rect();
        let frame = egui::Frame::window(&ctx.style()).inner_margin(design::DIALOG_PADDING);
        let mut content_size = design::dialog_content_size(viewport.size());
        if matches!(self, Self::ProjectSettings(_) | Self::FactorySettings) {
            content_size.x = (viewport.width()
                - 2.0 * (design::DIALOG_OUTER_GAP + design::DIALOG_PADDING as f32))
                .clamp(80.0, 1100.0);
        }
        if matches!(self, Self::Form(form) if form.is_project_editor()) {
            content_size.x = content_size.x.min(520.0);
        }
        if let Self::Form(form) = self {
            if form.intent_confirmation().is_some() {
                content_size.x = content_size.x.min(if form.method == "DELETE" || form.path.ends_with("/action") { 440.0 } else { 520.0 });
            }
        }
        if matches!(self, Self::SessionOptions(_)) { content_size.x = content_size.x.min(440.0); }
        if matches!(self, Self::Read { path, .. } if is_project_usage(path)) {
            content_size.x = content_size.x.min(460.0);
        }
        if matches!(self, Self::ModelSetupRequired | Self::ModelDefaultsConfigured { .. }) {
            content_size.x = content_size.x.min(480.0);
        }
        if matches!(self, Self::RestartLocalRunner { .. } | Self::RunnerDetails(_)) {
            content_size.x = content_size.x.min(480.0);
        }
        if matches!(self, Self::LocalCopy { .. }) {
            content_size.x = content_size.x.min(440.0);
            // Reserve room for the frame stroke and the spacing around the footer divider.
            content_size.y = (content_size.y - 16.0).max(0.0);
        }
        if matches!(self, Self::LocalFactory) {
            content_size.x = content_size.x.min(560.0);
            content_size.y = (content_size.y - 12.0).max(0.0);
        }
        if matches!(self, Self::RestartOfflineIntent { .. }) {
            content_size.x = content_size.x.min(440.0);
        }
        let width = content_size.x;
        let body_height = (content_size.y - 62.0).max(40.0);
        let height = (body_height - 160.0).max(80.0);
        let title = match &*self {
            Self::About => unreachable!("About uses its own full-bleed layout"),
            Self::Onboarding => crate::tr!("Willkommen bei YoloForge").into(),
            Self::Connection { .. } => crate::tr!("Mit Factory verbinden").into(),
            Self::LocalFactory => crate::tr!("Lokale Factory").into(),
            Self::RemoveLocalRunner { .. } => crate::tr!("Lokalen Runner entfernen").into(),
            Self::RestartLocalRunner { .. } => crate::tr!("Lokalen Runner neu starten").into(),
            Self::RestartOfflineIntent { .. } => crate::tr!("Intent neu starten").into(),
            Self::RunnerDetails(editor) if editor.confirm_remove => crate::tr!("Runner entfernen").into(),
            Self::RunnerDetails(_) => crate::tr!("Runner-Details").into(),
            Self::RemoveOfflineTask(_) => crate::tr!("Lokale Aufgabe entfernen").into(),
            Self::Task(task) => if task.read_only {
                crate::tr!("Aufgabe anzeigen · schreibgeschützt")
            } else if task.draft.ticket.is_some() {
                crate::tr!("Aufgabe bearbeiten")
            } else {
                crate::tr!("Neue Aufgabe")
            }
            .into(),
            Self::TaskEditing { .. } | Self::TaskQueue(_) => unreachable!("Task admission uses a window overlay"),
            Self::IntentHistory { .. } => crate::tr!("Verlauf").into(),
            Self::Form(form) if form.is_project_create() => match form.body["_create_kind"].as_str() {
                Some("new") => crate::tr!("Neues Projekt"),
                Some("import") => crate::tr!("Projekt importieren"),
                _ => crate::tr!("Projekt hinzufügen"),
            }.into(),
            Self::Form(form) => crate::i18n::label(&form.title).into(),
            Self::SessionOptions(options) => options.kind.title().into(),
             Self::ProjectSettings(settings) => settings.title(app),
             Self::LocalCopy { confirm_remove: true, .. } => crate::tr!("Zuordnung entfernen").into(),
             Self::LocalCopy { .. } => crate::tr!("Lokale Kopie").into(),
            Self::ConnectionInfo => crate::tr!("Verbindungsübersicht").into(),
            Self::FactorySettings => crate::tr!("Factory-Einstellungen").into(),
            Self::ModelSetupRequired => crate::tr!("Modellprovider einrichten").into(),
            Self::ModelDefaultsConfigured { .. } => crate::tr!("Default-Modelle eingerichtet").into(),
            Self::Read { title, .. } => crate::i18n::label(title).into(),
        };
        let title=if let Self::Task(task) | Self::IntentHistory { task, .. } = &*self {
            task.draft.ticket.and_then(|id|app.snapshot.as_ref()?.tickets.iter().find(|t|t.id==id))
                .map(|ticket| task_summary(app.snapshot.as_deref().unwrap(), ticket)).unwrap_or(title)
        } else {title};
        let mut header_close = false;
        let modal_id = match self {
            Self::Form(f) => egui::Id::new(("factory-form", f.id)),
            Self::Task(t) => egui::Id::new(("factory-task", t.id)),
            Self::IntentHistory { task, .. } => egui::Id::new(("intent-history", task.id)),
            Self::Read { request, .. } => egui::Id::new(("factory-read", *request)),
            Self::ProjectSettings(settings) => {
                egui::Id::new(("factory-project-settings", settings.project))
            }
            Self::FactorySettings => egui::Id::new("factory-settings-dialog"),
            Self::ModelSetupRequired => egui::Id::new("factory-model-setup-required"),
            Self::ModelDefaultsConfigured { .. } => egui::Id::new("factory-model-defaults-configured"),
            Self::RestartLocalRunner { id, .. } => egui::Id::new(("factory-runner-restart", *id)),
            Self::RestartOfflineIntent { ticket, .. } => egui::Id::new(("factory-offline-intent-restart", *ticket)),
            Self::RunnerDetails(editor) => egui::Id::new(("factory-runner-details", editor.id)),
            Self::LocalCopy { project, .. } => egui::Id::new(("factory-local-copy", *project)),
            _ => egui::Id::new("factory-dialog"),
        };
        let modal = egui::Modal::new(modal_id).frame(frame);
        let modal = if matches!(self, Self::Task(task) if !task.read_only) {
            modal.area(egui::Modal::default_area(modal_id)
                // Area constraints also clip the modal backdrop. Keep them at
                // window size and apply the dialog's bottom gap via its anchor.
                .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -design::DIALOG_OUTER_GAP))
                .constrain_to(viewport))
        } else if matches!(self, Self::LocalCopy { .. }) {
            modal.area(egui::Modal::default_area(modal_id).constrain_to(viewport.shrink(design::DIALOG_OUTER_GAP)))
        } else {
            modal
        };
        let blocked = matches!(self, Self::Task(task) if task.is_transferring(app))
            .then_some(crate::tr!("Der Intent wird gerade übertragen."))
            .or_else(|| matches!(self, Self::Form(form) if form.intent_confirmation_loading(app))
                .then(|| design::pending(true)).flatten());
        let response = modal.show(ctx, |ui| {
            if app.image_preview.is_some() {
                ui.disable();
            }
            let mut draw = |ui: &mut egui::Ui| {
                ui.set_width(width);
                // Give the auto-sized Area the full available limit, not a fixed
                // height or its previous small content height.
                 ui.set_max_height(content_size.y);
                 let header_top = ui.cursor().top();
                   let logo = match self {
                       Self::Task(task) if !task.read_only && task.draft.ticket.is_none() => app.available_projects()
                            .iter().find(|project| project.id == task.draft.project),
                       _ => None,
                   };
                    if matches!(self, Self::LocalFactory | Self::Connection { .. }) {
                        header_close = factory_dialog_header(ui, &title, matches!(self, Self::LocalFactory));
                    } else if matches!(self, Self::Onboarding) {
                        design::content_header(ui, &title, [], None, None, false, false);
                    } else {
                        header_close = design::dialog_header_with_logo(ui, &title, logo).clicked();
                    }
                  ui.separator();
                  let body_height = (content_size.y - (ui.cursor().top() - header_top)).max(40.0);
                  if let Self::SessionOptions(options) = self {
                      close = options.show(ui, app, body_height);
                      return;
                  }
                  if let Self::IntentHistory { task, .. } = self {
                      close = egui::ScrollArea::vertical().max_height(body_height).show(ui, |ui| {
                          task.show_history_body(ui, app, true)
                      }).inner;
                      return;
                  }
                if let Self::Task(task) = self {
                    close = task.show_layout(ui,app,body_height,modal_id);
                    return;
                }
                 if let Self::ProjectSettings(settings)=self {
                    close=settings.show(ui,app,body_height);
                    return;
                 }
                 if let Self::LocalCopy { project, confirm_remove } = self {
                     show_local_copy(ui, app, *project, confirm_remove, body_height);
                     return;
                 }
                 if let Self::FactorySettings = self {
                     let mut settings = app.factory_settings.take()
                         .unwrap_or_else(crate::project_settings::ProjectSettings::factory);
                     close = settings.show(ui, app, body_height);
                     app.factory_settings = Some(settings);
                      return;
                 }
                 if let Self::ModelSetupRequired = self {
                     crate::model_settings::show_setup_wizard(ui, app, body_height);
                     return;
                 }
                 if let Self::ModelDefaultsConfigured { model } = self {
                     ui.label(crate::tr!("Die Factory hat deine Default-Modelle automatisch eingerichtet."));
                     ui.label(crate::tr!("Standardmodell: {model}", model = model));
                     ui.label(crate::tr!("Alle Rollen verwenden dieses Modell, solange kein eigenes Rollenmodell gewählt ist."));
                     ui.add_space(8.0);
                     ui.horizontal(|ui| ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                         if design::accent_button(ui, egui::Button::new(crate::tr!("Zu den Default-Modellen")), None, BLUE.gamma_multiply(0.7)).clicked() {
                             close = true;
                         }
                     }));
                     return;
                 }
                  if matches!(self, Self::ConnectionInfo) {
                      egui::ScrollArea::vertical().id_salt((modal_id, "body"))
                         .max_height((body_height - 60.0).max(40.0))
                         .auto_shrink([false, true])
                         .show(ui, |ui| crate::connection_info::show(ui, app));
                     ui.add_space(12.0);
                     crate::connection_info::actions(ui, app);
                      return;
                  }
                  if matches!(self, Self::LocalFactory) {
                      let progress = app.local_startup.get_or_insert_with(Default::default);
                       let has_actions = progress.error.is_some()
                           || (progress.connected_at.is_some() && progress.runner_warning.is_some());
                      let _body = egui::ScrollArea::vertical().id_salt((modal_id, "local-startup"))
                          .animated(false)
                          .max_height((body_height - if has_actions { 72.0 } else { 0.0 }).max(0.0))
                          .min_scrolled_height(0.0).auto_shrink([false, true])
                          .show(ui, |ui| progress.show_body(ui, app.error.as_deref()));
                      #[cfg(test)]
                      ui.ctx().data_mut(|data| data.insert_temp(egui::Id::new("test-local-startup-body"),
                          egui::Rect::from_min_size(_body.inner_rect.min,
                              egui::vec2(_body.inner_rect.width(), _body.inner_rect.height().min(_body.content_size.y)))));
                      let (retry, finished) = if has_actions {
                          ui.separator();
                          design::dialog_footer(ui, |ui| progress.show_actions(ui))
                       } else { progress.show_actions(ui) };
                      if retry { app.start_local_factory(); close = true; }
                      else if finished { close = true; }
                      return;
                  }
                if let Self::RunnerDetails(editor) = self {
                    close = editor.show(ui, app, body_height, modal_id);
                    return;
                }
                if let Self::RestartOfflineIntent { ticket, revision, summary } = self {
                    let text_limit = (body_height - design::SETTINGS_FOOTER_HEIGHT - 12.0).max(0.0);
                    let text = egui::WidgetText::from(summary.as_str()).into_galley(
                        ui, Some(egui::TextWrapMode::Wrap), ui.available_width(), egui::TextStyle::Body,
                    );
                    let _body = if text.size().y <= text_limit {
                        ui.label(text).rect
                    } else {
                        egui::ScrollArea::vertical().id_salt((modal_id, "offline-restart"))
                            .max_height(text_limit).min_scrolled_height(0.0).auto_shrink([false, true])
                            .show(ui, |ui| { ui.label(text); }).inner_rect
                    };
                    #[cfg(test)]
                    ui.ctx().data_mut(|d| d.insert_temp(modal_id.with("test-restart-body"), _body));
                    ui.add(egui::Separator::default().spacing(6.0));
                    design::dialog_footer(ui, |ui| {
                        let confirm = design::button(ui, egui::Button::new(crate::tr!("Intent neu starten")),
                            design::offline(app.online));
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| d.insert_temp(modal_id.with("test-restart-confirm"), confirm.rect));
                        if confirm.clicked() {
                            app.write(crate::tr!("Auf anderem Runner neu starten"), "POST",
                                format!("/v1/tasks/{ticket}/restart-offline"),
                                json!(factory_protocol::desktop_reads::RestartOffline { request_id: RequestId::new(), expected_revision: *revision }));
                            close = true;
                        }
                    });
                    return;
                }
                if let Self::RestartLocalRunner { id, name } = self {
                   let _body = egui::ScrollArea::vertical().id_salt((modal_id, "body"))
                      .max_height((body_height - 72.0).max(24.0)).auto_shrink([false, true])
                      .show(ui, |ui| {
                          ui.label(crate::tr!("„{name}“ mit der installierten Runner-Version neben dieser GUI neu starten?", name = name));
                           ui.label(crate::tr!("Identität, Zugang und Journal bleiben erhalten. Laufende Arbeit wird unterbrochen und danach fortgesetzt."));
                       });
                   #[cfg(test)]
                   ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("test-runner-restart-body"), (_body.inner_rect, _body.content_size)));
                  ui.add_space(12.0);
                  ui.separator();
                   let footer_bottom = ui.cursor().top() + design::SETTINGS_FOOTER_HEIGHT;
                   design::settings_footer(ui, footer_bottom, |ui| {
                       let confirm = design::button(ui,
                             egui::Button::new(crate::tr!("Runner neu starten")),
                             design::pending(app.local_runners_busy));
                      #[cfg(test)]
                      ui.ctx().data_mut(|d| {
                          d.insert_temp(egui::Id::new("test-runner-restart-confirm"), confirm.rect);
                          d.insert_temp(egui::Id::new("test-runner-restart-confirm-enabled"), confirm.enabled());
                      });
                       if confirm.clicked() {
                           app.manage_local_runners(crate::local_runners::Action::Restart { id: *id });
                          close = true;
                      }
                      if ui.button(crate::tr!("Abbrechen")).clicked() { close = true; }
                   });
                   return;
              }
              match self {
                  Self::Form(form) if form.is_project_create() => {
                      close = form.show_project_create(ui, app, body_height);
                      return;
                  }
                  Self::Form(form) if form.is_project_delete() => {
                     let body = egui::ScrollArea::vertical().id_salt((modal_id, "body"))
                         .max_height((body_height - design::SETTINGS_FOOTER_HEIGHT - 12.0).max(0.0))
                         .auto_shrink([false, true])
                         .show(ui, |ui| form.show(ui, app, height));
                     close = body.inner;
                     if !close {
                         ui.separator();
                         form.show_delete_footer(ui, app);
                     }
                     #[cfg(test)]
                     ui.ctx().data_mut(|data| data.insert_temp(modal_id.with("test-body-scroll"), (body.inner_rect, body.content_size)));
                     return;
                 }
                 Self::Form(form) if form.intent_confirmation().is_some() => {
                     let (action, color, test_id) = form.intent_confirmation().unwrap();
                     form.restore_pending(app);
                     if form.request.is_some_and(|id| app.responses.get(&id).is_some_and(Result::is_ok)) {
                         close = true;
                         return;
                     }
                      const DIVIDER_HEIGHT: f32 = 6.0;
                      let text_limit = (body_height - design::SETTINGS_FOOTER_HEIGHT
                          - DIVIDER_HEIGHT - 2.0 * ui.spacing().item_spacing.y).max(0.0);
                      let text = egui::WidgetText::from(form.help.as_str()).into_galley(
                          ui, Some(egui::TextWrapMode::Wrap), ui.available_width(), egui::TextStyle::Body,
                      );
                      // A short confirmation is just text and actions. Only give
                      // the message a scroll viewport when it would crowd out the footer.
                      if text.size().y <= text_limit {
                          let _label = ui.label(text);
                          #[cfg(test)]
                          ui.ctx().data_mut(|d| d.insert_temp(modal_id.with("test-confirmation-body"), (_label.rect, false)));
                      } else {
                          let _body = egui::ScrollArea::vertical().id_salt((modal_id, "body"))
                              .max_height(text_limit).min_scrolled_height(0.0).auto_shrink([false, true])
                              .show(ui, |ui| { ui.label(&form.help); });
                          #[cfg(test)]
                          ui.ctx().data_mut(|d| d.insert_temp(modal_id.with("test-confirmation-body"), (_body.inner_rect, true)));
                      }
                      ui.add(egui::Separator::default().spacing(DIVIDER_HEIGHT));
                     close = form.show_intent_confirmation(ui, app, action, color, test_id);
                     return;
                 }
                 _ => {}
             }
             let _body = egui::ScrollArea::vertical().id_salt((modal_id, "body")).max_height(body_height).auto_shrink([false, true]).show(ui, |ui| {
             match self {
                 Self::Onboarding => {
                     ui.label(crate::tr!("Wie möchtest du deine Factory nutzen?"));
                     ui.add_space(16.0);
                     ui.columns(2, |columns| {
                         if onboarding_tile(&mut columns[0], true, body_height - 52.0).clicked() {
                             app.start_local_factory();
                             close = true;
                         }
                         if onboarding_tile(&mut columns[1], false, body_height - 52.0).clicked() {
                             app.dialog = Some(Self::connection(app.server.clone()));
                             close = true;
                         }
                     });
                 }
                  Self::About => unreachable!("About uses its own full-bleed layout"),
                  Self::RestartLocalRunner { .. } => unreachable!("Restart uses a fixed footer"),
                  Self::RestartOfflineIntent { .. } => unreachable!("Restart uses a fixed footer"),
                   Self::RunnerDetails(_) => unreachable!("Runner details use a fixed footer"),
                   Self::LocalCopy { .. } => unreachable!("Local copy uses a fixed footer"),
                Self::ConnectionInfo=>crate::connection_info::show(ui,app),
                Self::Connection { server, token } => {
                    ui.label(crate::tr!("Serveradresse (HTTPS oder Loopback)")); ui.add(design::singleline(server).desired_width(f32::INFINITY));
                    ui.label(crate::tr!("Zugangstoken")); ui.add(design::singleline(token).password(true).desired_width(f32::INFINITY));
                    ui.small(crate::tr!("Die Verbindung wird für den nächsten Start im Benutzerverzeichnis gespeichert."));
                    ui.horizontal(|ui| {
                        if design::accent_button(ui,egui::Button::new(crate::tr!("Verbinden")),
                            app.connection_active().then_some(crate::tr!("Die Verbindung wird gerade hergestellt.")),BLUE.gamma_multiply(0.7)).clicked() {
                            match app.connect(server.clone(), token.clone()) {
                                Ok(()) => close = true,
                                Err(e) => app.notice_error(e),
                            }
                        }
                    });
                }
                Self::LocalFactory => unreachable!("Local startup has a fixed footer"),
                Self::RemoveLocalRunner { id, name } => {
                    ui.label(crate::tr!("„{name}“ stoppen und aus den gespeicherten lokalen Runnern entfernen?", name = name));
                    ui.label(crate::tr!("Der Runner wird beim nächsten GUI-Start nicht mehr gestartet. Journale und Arbeitsdaten bleiben erhalten."));
                    let busy = app.snapshot.as_ref().is_none_or(|s| crate::local_runners::busy(s, *id));
                    if busy {
                        ui.label(crate::tr!("Dieser Runner hat noch nicht abgeschlossene Aufträge. Diese zuerst abschließen."));
                    }
                    ui.horizontal(|ui| {
                         if design::button(ui, egui::Button::new(crate::tr!("Runner entfernen")),
                             design::offline(app.online).or(design::pending(app.local_runners_busy))
                                 .or(design::incompatible(crate::infrastructure::runner_management_incompatible(app)))
                                 .or((!app.access.as_ref().is_some_and(|access| access.role == DeviceRole::Admin))
                                     .then_some(crate::tr!("Ein Admin-Zugang ist erforderlich.")))
                                  .or(busy.then_some(crate::tr!("Dieser Runner hat noch nicht abgeschlossene Aufträge. Diese zuerst abschließen.")))).clicked() {
                            app.manage_local_runners(crate::local_runners::Action::Remove(*id));
                            close = true;
                        }
                        if ui.button(crate::tr!("Abbrechen")).clicked() { close = true; }
                    });
                }
                Self::RemoveOfflineTask(id) => {
                    ui.label(crate::tr!("Diese lokal vorbereitete Aufgabe samt Anhängen entfernen?"));
                    ui.horizontal(|ui| {
                        let blocked = match app.settings.offline_tasks.iter().find(|t| t.id == *id) {
                            None => Some(crate::tr!("Der lokale Intent ist nicht mehr vorhanden.")),
                            Some(task) => task.sync_request.is_some().then_some(crate::tr!("Der Intent wird gerade synchronisiert.")),
                        };
                        if design::button(ui, egui::Button::new(crate::tr!("Entfernen")), blocked).clicked() {
                            app.settings.offline_tasks.retain(|t| t.id != *id);
                            app.settings_dirty = true;
                            close = true;
                        }
                        if ui.button(crate::tr!("Abbrechen")).clicked() { close = true; }
                    });
                }
                 Self::Task(_) => {},
                 Self::IntentHistory { .. } => unreachable!(),
                Self::ProjectSettings(_)=>{},
                 Self::FactorySettings=>{},
                 Self::ModelSetupRequired=>{},
                 Self::ModelDefaultsConfigured { .. }=>{},
                  Self::TaskEditing { .. } | Self::TaskQueue(_) => unreachable!(),
                Self::Form(form) => close = form.show(ui, app, if form.is_project_editor() { body_height } else { height }),
                Self::SessionOptions(_) => unreachable!("Session settings use a fixed footer"),
                Self::Read { request, path, .. } if path.starts_with("/v1/directs/") && path.ends_with("/result-intent") => {
                    match app.responses.get(request) {
                        None => { crate::skeleton::show(ui, crate::skeleton::Kind::Rows); }
                        Some(Ok(value)) => {
                            if let Some(ticket)=value["ticket_id"].as_str().and_then(|id|id.parse().ok()) {
                                if ui.button(crate::tr!("Verknüpften Intent öffnen")).clicked() { app.view_intent(ticket);close=true; }
                            } else { ui.label(crate::tr!("Kein Intent aus diesem Chat erstellt.")); }
                        }
                        Some(Err(_)) => { app.notice(crate::tr!("Verknüpfter Intent konnte nicht geladen werden."));close=true; }
                    }
                }
                Self::Read { request, path, .. } if is_project_usage(path) => {
                    match app.responses.get(request) {
                        Some(Ok(value)) => match serde_json::from_value::<ProjectUsage>(value.clone()) {
                            Ok(report) => {
                                let created = app.snapshot.as_ref()
                                    .and_then(|s| s.projects.iter().find(|p| p.id == report.project_id))
                                    .map(|p| p.created_unix_ms);
                                project_usage_summary(ui, &report, created, chrono::Local::now().date_naive());
                            }
                            Err(error) => usage_load_failed(ui, &crate::tr!("Verbrauch konnte nicht ausgewertet werden: {}", error)),
                        },
                        Some(Err(error)) => usage_load_failed(ui, &crate::tr!("Verbrauch konnte nicht geladen werden: {}", error.message)),
                        None => {
                            ui.colored_label(MUTED, crate::tr!("Verbrauch wird geladen …"));
                            crate::skeleton::show(ui, crate::skeleton::Kind::Rows);
                        }
                    }
                    if ui.add_enabled(app.responses.contains_key(request),egui::Button::new(crate::tr!("Neu laden"))).clicked() {
                        *request=app.next_request;
                        app.next_request+=1;
                        app.in_flight.insert(*request);
                        app.backend.request(*request,"GET".into(),path.clone(),Value::Null);
                    }
                }
                Self::Read { request, path, .. } => {
                    egui::ScrollArea::both().id_salt("read-dialog").max_height(height).show(ui, |ui| {
                        match app.responses.get(request).cloned() {
                            Some(Ok(value)) => { read_content(ui, app, &value, path); },
                            Some(Err(e)) => { ui.colored_label(RED, &e.message); },
                            None => { crate::skeleton::show(ui, crate::skeleton::Kind::Form); },
                        }
                    });
                    ui.horizontal(|ui| { if ui.button(crate::tr!("Schließen")).clicked() { close = true; }
                        if path != "/v1/devices" {
                            if let Some(Ok(v)) = app.responses.get(request) { if ui.button(crate::tr!("Exportieren …")).clicked() { app.backend.save_json("yoloforge-details.json", v.clone()); } }
                        }
                    });
                }
            }
            });
            #[cfg(test)]
            ui.ctx().data_mut(|data| data.insert_temp(modal_id.with("test-body-scroll"), (_body.inner_rect,_body.content_size)));
            };
            if blocked.is_some() {
                design::action_scope(ui, blocked, draw);
            } else {
                draw(ui);
            }
        });
        #[cfg(test)]
        if matches!(self, Self::ModelSetupRequired) {
            ctx.data_mut(|data| data.insert_temp(egui::Id::new("test-model-setup-rect"), response.response.rect));
        }
        #[cfg(test)]
        if matches!(self, Self::IntentHistory { .. }) {
            ctx.data_mut(|data| data.insert_temp(egui::Id::new("test-intent-history-bounds"), response.response.rect));
        }
        #[cfg(test)]
        if matches!(self, Self::LocalCopy { .. }) {
            ctx.data_mut(|data| data.insert_temp(egui::Id::new("test-local-copy-bounds"), response.response.rect));
        }
        if let Self::ProjectSettings(settings) = self {
            if !close && !settings.confirmation_open()
                && (header_close || response.should_close()) {
                close = settings.request_close(app);
            }
            if !close {
                close = settings.overlay(ctx, app);
            }
         } else if matches!(self, Self::FactorySettings) {
            if let Some(mut settings) = app.factory_settings.take() {
                if !close && !settings.confirmation_open() && (header_close || response.should_close()) {
                    close = settings.request_close(app);
                }
                if !close {
                    close = settings.overlay(ctx, app);
                }
                app.factory_settings = Some(settings);
            }
         } else if matches!(self, Self::Task(task) if task.is_transferring(app))
            || matches!(self, Self::Form(form) if form.intent_confirmation_loading(app))
        {
            design::dialog_loading_overlay(&response.response, frame.corner_radius);
        } else if !matches!(self, Self::Onboarding | Self::LocalFactory) && app.image_preview.is_none() && (header_close || response.should_close()) {
            close = true;
        }
        if !close && matches!(self, Self::FactorySettings) {
            crate::model_settings::show_add_dialog(ctx, app);
        }
        if !close && matches!(self, Self::ModelSetupRequired) {
            crate::model_settings::show_add_dialog(ctx, app);
        }
        // Closing always preserves task drafts, including unconfirmed requests in the journal.
        if let Self::Task(task) = self {
            if task.dirty || close {
                task.persist(app);
                task.dirty = false;
            }
        }
        if close {
            if matches!(self, Self::ModelSetupRequired) {
                crate::model_settings::cancel_setup(app);
            }
            if matches!(self, Self::Connection { .. }) && !app.connection_active() && app.dialog.is_none() {
                app.dialog = Some(Self::Onboarding);
            }
            if matches!(self, Self::ModelDefaultsConfigured { .. }) {
                crate::model_settings::open_defaults(app);
            }
            if let Self::FactorySettings = self {
                if let Some(settings) = app.factory_settings.take() {
                    settings.persist(app);
                    app.factory_settings = Some(settings);
                }
            }
            if let Self::ProjectSettings(settings) = self {
                settings.persist(app);
            }
            if let Self::Form(form) = self {
                form.persist(app);
            }
        }
        close
    }
}
