use super::*;

impl App {
    pub(crate) fn load_question_details(&mut self, question: &Question, retry: bool) {
        let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.archive_in_phase(self.snapshot.as_deref(), question.command_id))
        else {
            return;
        };
        self.load_question_details_for_tab(index, question, retry);
    }

    pub(crate) fn load_question_details_for_tab(
        &mut self,
        index: usize,
        question: &Question,
        retry: bool,
    ) {
        let Some(tab) = self.tabs.get_mut(index) else {
            return;
        };
        if retry {
            tab.question_details_failed = false;
        }
        if tab.question_details_failed || !tab.question_details_loading.is_empty() {
            return;
        }
        let mut ids = vec![question.id];
        if let Some(snapshot) = &self.snapshot {
            for q in &snapshot.questions {
                if ids.len() >= 25 {
                    break;
                }
                if q.id != question.id
                    && question_metadata_only(q)
                    && tab.archive_in_phase(Some(snapshot), q.command_id)
                {
                    ids.push(q.id);
                }
            }
        }
        tab.question_details_loading.extend(ids.iter().copied());
        self.backend.session_questions(tab.root, ids);
    }

    pub fn new(
        ctx: &egui::Context,
        server: String,
        screenshot: Option<std::path::PathBuf>,
        exit_after_ms: Option<u64>,
    ) -> Self {
        Self::new_impl(ctx, server, screenshot, exit_after_ms, None)
    }

    pub(crate) fn project_window(ctx: &egui::Context, source: &App, project: ProjectId) -> Self {
        Self::new_impl(
            ctx,
            source.server.clone(),
            None,
            None,
            Some((source, project)),
        )
    }

    pub(super) fn new_impl(
        ctx: &egui::Context,
        server: String,
        screenshot: Option<std::path::PathBuf>,
        exit_after_ms: Option<u64>,
        source: Option<(&App, ProjectId)>,
    ) -> Self {
        configure_style(ctx);
        egui_extras::install_image_loaders(ctx);
        #[cfg(test)]
        let use_defaults = crate::persistence::use_default_test_settings();
        #[cfg(not(test))]
        let use_defaults = false;
        let loaded = if let Some((source, _)) = source {
            Ok(source.settings.clone())
        } else if use_defaults {
            Ok(Settings::default())
        } else {
            crate::persistence::load_settings()
        };
        let settings_load_failed = loaded.is_err();
        let mut settings = Settings::from_startup(&loaded);
        if source.is_some() {
            settings.page = Page::default();
        }
        let mut remembered_local = None;
        let connection_load_failed = if settings_load_failed || use_defaults || source.is_some() {
            false
        } else {
            match crate::persistence::load_remembered_factory() {
                Ok(Some(connection)) => {
                    if let crate::persistence::RememberedConnection::Connected(profile) =
                        &connection
                    {
                        remembered_local = Some(profile.starts_local());
                    }
                    settings.apply_remembered_factory(connection);
                    false
                }
                Ok(None) => false,
                Err(_) => true,
            }
        };
        #[cfg(test)]
        let settings = Settings {
            language: crate::i18n::Language::German,
            ..settings
        };
        crate::i18n::set_language(settings.language);
        let explicit = !server.is_empty();
        let server = settings.startup_server(server);
        let stored_credential = settings.credential_for(&server).cloned();
        let backend = source.map_or_else(
            || Backend::new(ctx.clone()),
            |(source, project)| source.backend.project_window(ctx.clone(), project),
        );
        let next_request = settings
            .pending
            .iter()
            .map(|r| r.id)
            .chain(settings.merger_submissions.iter().map(|s| s.local_request))
            .chain(settings.project_saves.iter().map(|s| s.request()))
            .max()
            .unwrap_or(0)
            + 1;
        let mut app = Self {
            project_window_request: None,
            native_project_windows: source.is_some(),
            factory_flow: crate::overview::FlowState::default(),
            local_runners: vec![],
            local_startup: None,
            sync_details: Default::default(),
            sync_cli: Default::default(),
            sync_status: Default::default(),
            ai_providers: Default::default(),
            statistics: Default::default(),
            tab_activity: Default::default(),
            local_copy_status: Default::default(),
            local_copy_error_toasts: Default::default(),
            header_presence: None,
            local_copy_picker: None,
            local_copy_generation: 0,
            session_prompts: BTreeMap::new(),
            last_chat: None,
            chat_creation: None,
            session_attachment_target: None,
            question_attachment_target: None,
            queued_session_prompts: BTreeMap::new(),
            reported_session_failures: BTreeSet::new(),
            confirmed_session_prompts: BTreeMap::new(),
            local_runners_busy: false,
            restarting_runner: None,
            restoring_local_runners: false,
            action_errors: vec![],
            restore_local_runners_at: None,
            markdown_cache: egui_commonmark::CommonMarkCache::default(),
            task_payloads: BTreeMap::new(),
            intent_archive: Default::default(),
            intent_archive_refs: BTreeSet::new(),
            kept_active_intents: BTreeMap::new(),
            desktop_window: None,
            desktop_view_error: None,
            activity_counts: None,
            direct_counts: None,
            desktop_cached_pages: 0,
            desktop_pages: Vec::new(),
            desktop_attachments: BTreeMap::new(),
            navigation_counts: None,
            project_picker: Default::default(),
            indexed_contexts: BTreeSet::new(),
            offline_restart_revisions: BTreeMap::new(),
            intent_context_next: BTreeMap::new(),
            intent_context_pending: BTreeSet::new(),
            intent_integrations: BTreeMap::new(),
            intent_review_outcomes: BTreeMap::new(),
            intent_phase_poll: BTreeMap::new(),
            intent_context_errors: BTreeMap::new(),
            intent_integration_pending: BTreeSet::new(),
            session_context_next: BTreeMap::new(),
            session_context_loading: BTreeSet::new(),
            session_context_errors: BTreeMap::new(),
            session_context_loaded: BTreeSet::new(),
            session_workspaces: BTreeMap::new(),
            opening_archived_intent: None,
            task_loading: BTreeMap::new(),
            task_errors: BTreeMap::new(),
            lists: BTreeMap::new(),
            view_states: BTreeMap::new(),
            backend,
            settings,
            server: server.clone(),
            pending_credential: None,
            server_peer: None,
            internet_tunnel_endpoint: std::env::var("YOLOFORGE_INTERNET_TUNNEL_ENDPOINT").ok(),
            snapshot: None,
            online: false,
            connecting: false,
            access: None,
            updated: None,
            error: loaded
                .err()
                .map(|e| crate::tr!("Einstellungen konnten nicht geladen werden: {e}", e = e)),
            instances: vec![],
            clients: vec![],
            client_error: None,
            instance_error: None,
            notifications: vec![],
            unread_notifications: vec![],
            unread_notifications_before: None,
            unread_notifications_loading: false,
            show_unread_notifications: false,
            notification_error: None,
            unread: 0,
            notification_before: None,
            notifications_initialized: false,
            latest_notification: 0,
            events: Default::default(),
            event_cursor: 0,
            confirmed_intent_deletions: BTreeSet::new(),
            events_loading: false,
            event_before: None,
            next_events_poll: Instant::now(),
            tabs: vec![],
            active_tab: 0,
            dialog: None,
            pending_chat_archive_questions: Vec::new(),
            image_preview: None,
            factory_settings: None,
            models: Default::default(),
            detail: None,
            query: String::new(),
            task_filter: 0,
            sessions_closed: false,
            log_source: None,
            log_severity: crate::diagnostics::Severity::default(),
            log_export_options: None,
            log_view: Default::default(),
            gui_log: VecDeque::new(),
            runner_log: VecDeque::new(),
            runner_process_logs: crate::runner_logs::Monitor::default(),
            skill_settings: BTreeMap::new(),
            factory_skills: Default::default(),
            mcp_settings: Default::default(),
            responses: BTreeMap::new(),
            subagents: Default::default(),
            releases: Default::default(),
            in_flight: BTreeSet::new(),
            discussion_implementation_requests: BTreeMap::new(),
            delivery_retry_after: BTreeMap::new(),
            delivery_actions: BTreeMap::new(),
            notices: vec![],
            next_request,
            agents: Default::default(),
            settings_dirty: false,
            language_save: None,
            next_save: Instant::now(),
            next_tick: None,
            previews: hashlink::LruCache::new(128),
            preview_dimensions: hashlink::LruCache::new(128),
            started: Instant::now(),
            screenshot,
            screenshot_requested: false,
            exit_after_ms,
        };
        if let Some((source, project)) = source {
            app.settings.project = Some(project);
            app.snapshot = source.snapshot.clone();
            app.online = source.online;
            app.connecting = source.connecting;
            app.access = source.access.clone();
            app.local_runners = source.local_runners.clone();
            app.next_request = source.next_request;
            app.restore_workspace();
            return app;
        }
        // Keep the actual format/read error on the usable UI, but do not
        // restore services, credentials or automatic connections from defaults.
        if settings_load_failed {
            return app;
        }
        app.restore_startup_workspace();
        if connection_load_failed {
            app.notice(crate::tr!(
                "Gespeicherte Factory-Verbindung konnte nicht geladen werden."
            ));
        }
        if !cfg!(test) {
            match crate::local_runners::load() {
                Ok(runners) => app.local_runners = runners,
                Err(e) => {
                    app.error = Some(e.to_string());
                    app.notice_error(crate::tr!(
                        "Gespeicherte lokale Runner konnten nicht geladen werden."
                    ));
                }
            }
        }
        if app.resume_local_factory(explicit, remembered_local) {
            return app;
        }
        let (token, credential_file) = match (
            explicit.then(|| std::env::var("FACTORY_TOKEN")).transpose(),
            explicit
                .then(|| std::env::var_os("FACTORY_TOKEN_FILE"))
                .flatten(),
        ) {
            (Ok(Some(token)), None) => (Some(token), None),
            (Ok(None) | Err(_), source) => {
                let (file, keep_path) = match source {
                    Some(path) => (Some(std::path::PathBuf::from(path)), false),
                    None => (stored_credential, true),
                };
                let token = file
                    .as_ref()
                    .and_then(|path| match std::fs::read_to_string(path) {
                        Ok(token) => Some(token.trim_end_matches(['\r', '\n']).to_owned()),
                        Err(_) => {
                            app.notice_error(crate::tr!(
                                "Gespeichertes Zugangstoken konnte nicht gelesen werden."
                            ));
                            None
                        }
                    });
                (token, if keep_path { file } else { None })
            }
            (Ok(Some(_)), Some(_)) => {
                let error =
                    crate::tr!("Nur FACTORY_TOKEN oder FACTORY_TOKEN_FILE setzen, nicht beides.");
                app.error = Some(error.into());
                app.notice_error(error);
                (None, None)
            }
        };
        if let Some(token) = token {
            if cfg!(test) {
                return app;
            }
            if let Err(error) = app.connect_with_credential(server, token, credential_file) {
                app.error = Some(error);
                app.notice_error(crate::tr!(
                    "Factory-Verbindung konnte nicht eingerichtet werden."
                ));
                app.dialog = Some(Dialog::connection(app.server.clone()));
            }
        } else {
            app.dialog = Some(if server.is_empty() {
                Dialog::Onboarding
            } else {
                Dialog::connection(server)
            });
        }
        app
    }

    pub fn connect(&mut self, server: String, token: String) -> Result<(), String> {
        self.connect_with_credential(server, token, None)?;
        self.local_startup = None;
        Ok(())
    }

    pub(super) fn connect_with_credential(
        &mut self,
        server: String,
        token: String,
        credential_file: Option<std::path::PathBuf>,
    ) -> Result<(), String> {
        if self.connection_active() {
            return Err(crate::tr!("Bitte zuerst die bestehende Verbindung trennen.").into());
        }
        if let Err(error) = self.backend.connect(&server, &token) {
            let error = error.to_string();
            self.record_gui_log(
                Severity::Error,
                format!("Factory connection setup failed: {error}"),
            );
            return Err(error);
        }
        if let Some(settings) = self.factory_settings.take() {
            settings.persist(self);
        }
        self.pending_credential = Some(match credential_file {
            Some(path) => ConnectionCredential::Existing(path),
            None => ConnectionCredential::New(token),
        });
        self.remember_workspace(true);
        self.server = server;
        self.server_peer = None;
        self.restore_local_runners_at = Some(Instant::now());
        self.snapshot = None;
        self.reset_global_reads();
        self.factory_flow.cancel_activity_requests();
        self.confirmed_session_prompts.clear();
        self.updated = None;
        self.online = false;
        self.begin_connection_attempt();
        self.error = None;
        self.previews.clear();
        self.preview_dimensions.clear();
        self.task_payloads.clear();
        self.intent_archive = Default::default();
        self.intent_archive_refs.clear();
        self.kept_active_intents.clear();
        self.desktop_window = None;
        self.desktop_view_error = None;
        self.activity_counts = None;
        self.direct_counts = None;
        self.desktop_cached_pages = 0;
        self.desktop_pages.clear();
        self.desktop_attachments.clear();
        self.navigation_counts = None;
        self.project_picker.clear();
        self.indexed_contexts.clear();
        self.offline_restart_revisions.clear();
        self.intent_context_next.clear();
        self.intent_context_pending.clear();
        self.intent_integrations.clear();
        self.intent_review_outcomes.clear();
        self.intent_phase_poll.clear();
        self.intent_context_errors.clear();
        self.intent_integration_pending.clear();
        self.session_context_next.clear();
        self.session_context_loading.clear();
        self.session_context_errors.clear();
        self.session_context_loaded.clear();
        self.session_workspaces.clear();
        self.opening_archived_intent = None;
        self.confirmed_intent_deletions.clear();
        self.task_loading.clear();
        self.task_errors.clear();
        self.lists.clear();
        self.view_states.clear();
        self.notifications.clear();
        self.unread_notifications.clear();
        self.unread_notifications_before = None;
        self.unread_notifications_loading = false;
        self.events.clear();
        self.log_view = Default::default();
        self.event_cursor = 0;
        self.event_before = None;
        self.events_loading = false;
        self.tabs.clear();
        self.queued_session_prompts.clear();
        self.reported_session_failures.clear();
        for (_, composer) in std::mem::take(&mut self.session_prompts) {
            composer.persist(self);
        }
        self.active_tab = 0;
        self.detail = None;
        self.responses.clear();
        self.releases = Default::default();
        self.skill_settings.clear();
        self.factory_skills = Default::default();
        self.mcp_settings = Default::default();
        self.in_flight.clear();
        self.delivery_retry_after.clear();
        self.delivery_actions.clear();
        self.notifications_initialized = false;
        self.latest_notification = 0;
        self.restore_workspace();
        Ok(())
    }

    pub(crate) fn reset_global_reads(&mut self) {
        self.header_presence = None;
        self.access = None;
        self.models = Default::default();
        self.ai_providers = Default::default();
        self.instances.clear();
        self.instance_error = None;
        self.clients.clear();
        self.client_error = None;
    }

    pub(super) fn remember_confirmed_connection(
        &mut self,
        save_token: impl FnOnce(&str, &str) -> anyhow::Result<std::path::PathBuf>,
        save_connection: impl FnOnce(&crate::persistence::RememberedFactory) -> anyhow::Result<()>,
    ) -> anyhow::Result<bool> {
        let Some(credential) = self.pending_credential.take() else {
            return Ok(false);
        };
        let path = match credential {
            ConnectionCredential::Existing(path) => path,
            ConnectionCredential::New(token) => save_token(&self.server, &token)?,
        };
        save_connection(&crate::persistence::RememberedFactory {
            local: Some(self.local_startup.is_some()),
            server: self.server.clone(),
            credential_file: path.clone(),
        })?;
        if self.settings.server == self.server
            && self.settings.credential_file.as_ref() == Some(&path)
        {
            return Ok(false);
        }
        self.settings.server = self.server.clone();
        self.settings.credential_file = Some(path);
        Ok(true)
    }

    pub fn connection_active(&self) -> bool {
        self.online || self.backend.is_connected()
    }

    pub fn runner_removed(&self, id: RunnerId) -> bool {
        self.local_runners
            .iter()
            .any(|runner| runner.id == id && runner.server == self.server && runner.removed)
    }

    pub fn manage_local_runners(&mut self, action: crate::local_runners::Action) {
        let local_restart = matches!(&action, crate::local_runners::Action::Restart { .. });
        if self.local_runners_busy
            || (!local_restart && (!self.online || !self.backend.is_connected()))
        {
            return;
        }
        self.local_runners_busy = true;
        self.restoring_local_runners = matches!(&action, crate::local_runners::Action::Restore);
        if let crate::local_runners::Action::Restart { id, .. } = &action {
            self.restarting_runner = Some(*id);
            self.notice(crate::tr!("Lokaler Runner wird neu gestartet …"));
            self.backend.context().request_repaint();
        }
        self.backend.local_runners(self.server.clone(), action);
    }

    pub(crate) fn take_due_local_runner_restore(&mut self, now: Instant) -> bool {
        if !self.online || !self.backend.is_connected() || self.local_runners_busy {
            return false;
        }
        let Some(at) = self.restore_local_runners_at else {
            return false;
        };
        if at > now {
            self.schedule_tick(at);
            return false;
        }
        self.restore_local_runners_at = None;
        true
    }

    pub fn disconnect(&mut self) {
        crate::directs::leave_current_chat(self);
        self.local_startup = None;
        if !cfg!(test) {
            if let Err(error) = crate::persistence::save_disconnected_factory() {
                self.record_gui_log(
                    Severity::Error,
                    format!("Could not save disconnected Factory preference: {error:#}"),
                );
                self.notice_error(crate::tr!(
                    "Trennen konnte nicht für den nächsten Start gespeichert werden."
                ));
            }
        }
        egui::Popup::close_all(self.backend.context());
        self.backend.disconnect();
        self.header_presence = None;
        self.intent_archive.invalidate();
        self.opening_archived_intent = None;
        self.factory_flow.cancel_activity_requests();
        self.pending_credential = None;
        self.server_peer = None;
        self.online = false;
        self.connecting = false;
        self.access = None;
        self.error = None;
        self.notice(crate::tr!("Verbindung zur Factory getrennt."));
        self.enter_offline_mode();
        self.dialog = Some(Dialog::Onboarding);
    }
}
