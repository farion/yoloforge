use super::*;

impl App {
    pub(crate) fn receive(&mut self) {
        self.backend.begin_receive();
        for index in 0..128 {
            let Ok(envelope) = self.backend.rx.try_recv() else {
                break;
            };
            if index == 127 {
                self.backend.continue_receive();
            }
            if envelope.generation != self.backend.generation && envelope.generation != u64::MAX {
                continue;
            }
            let raw_event = match envelope.event {
                Event::NotificationRead(epoch, event)
                    if epoch == self.backend.notification_epoch() =>
                {
                    *event
                }
                Event::NotificationRead(_, _) => continue,
                event => event,
            };
            let event = match raw_event {
                Event::DesktopView(query, view, pages) => {
                    if !self.backend.desktop_query_is_current(&query)
                        || query
                            .intent
                            .is_some_and(|id| self.confirmed_intent_deletions.contains(&id))
                    {
                        continue;
                    }
                    self.backend.desktop_loaded();
                    self.desktop_view_error = None;
                    self.desktop_cached_pages = pages.len();
                    self.desktop_pages = pages;
                    if let Some(id) = query.intent {
                        if let Some(row) = view.rows.iter().find(|row| row.id == id) {
                            self.observe_archive_membership(row);
                        }
                        self.offline_restart_revisions.remove(&id);
                        if let Some(row) = view
                            .rows
                            .iter()
                            .find(|row| row.id == id && view.runner_offline)
                        {
                            self.offline_restart_revisions.insert(id, row.revision);
                        }
                    }
                    self.desktop_window = Some((
                        query,
                        view.next,
                        view.next_sequence,
                        view.counts,
                        view.previous,
                    ));
                    self.desktop_attachments = view
                        .rows
                        .iter()
                        .map(|r| (r.id, r.attachment_count))
                        .collect();
                    self.navigation_counts = view.navigation;
                    self.project_picker = view.project_picker;
                    self.activity_counts = view.activity_counts;
                    self.direct_counts = view.direct_counts;
                    Event::Snapshot(Ok(view.snapshot))
                }
                Event::SnapshotAuthRejected(error) => {
                    if let Some(progress) = self.local_startup.as_mut().filter(|progress| {
                        progress.current == crate::local_startup::Step::Connection
                            && progress.connected_at.is_none()
                    }) {
                        progress.fail(error.clone());
                    }
                    self.pending_credential = None;
                    self.backend.disconnect();
                    if self.dialog.is_none() {
                        self.dialog = Some(Dialog::connection(self.server.clone()));
                    }
                    if (self.online || self.error.is_none())
                        && self
                            .settings
                            .pending
                            .iter()
                            .any(|r| r.server == self.server)
                    {
                        self.notice_error(crate::tr!("Die Anfrage bleibt gespeichert. Melde dich erneut bei derselben Factory an."));
                    }
                    Event::Snapshot(Err(error))
                }
                event => event,
            };
            match event {
                Event::DesktopView(..) | Event::SnapshotAuthRejected(_) => continue, // normalized above
                Event::SnapshotPeer(peer) => self.server_peer = peer,
                Event::Snapshot(Ok(s)) => self.receive_snapshot(s),
                Event::Snapshot(Err(e)) => {
                    self.header_presence = None;
                    if self.online {
                        self.intent_archive.invalidate();
                        self.opening_archived_intent = None;
                        self.backend.cancel_intent_archive_read();
                    }
                    self.server_peer = None;
                    // A slow first snapshot must not stop automatic reconnects
                    // or discard credentials awaiting successful confirmation.
                    // Rejected credentials are handled by SnapshotAuthRejected.
                    self.connection_lost(e);
                }
                Event::Presence(presence) => {
                    self.factory_connected();
                    crate::local_runners::reconcile(
                        &mut self.local_runners,
                        &self.server,
                        &presence.runners,
                    );
                    crate::tab_activity::presence_changed(self, &presence.runners);
                    if let Some(snapshot) = &mut self.snapshot {
                        let snapshot = std::sync::Arc::make_mut(snapshot);
                        snapshot.server_resources = presence.server_resources;
                        snapshot.runners.clone_from(&presence.runners);
                    }
                    self.header_presence = Some(crate::connection_info::HeaderPresence {
                        connected_desktops: presence.connected_desktops,
                        runners: presence.runners,
                        projects: presence.project_sync,
                        activity: presence.runner_activity,
                        work: presence.runner_work,
                    });
                    self.instances = presence.instances;
                    self.clients = presence.clients;
                    self.instance_error = None;
                    self.client_error = None;
                }
                Event::PresenceFailure(error) => {
                    self.header_presence = None;
                    self.connection_lost(error);
                }
                Event::DesktopViewFailed(query, failure) => {
                    if !self.backend.desktop_query_is_current(&query)
                        || query
                            .intent
                            .is_some_and(|id| self.confirmed_intent_deletions.contains(&id))
                    {
                        continue;
                    }
                    self.backend.desktop_loaded();
                    if let Some(id) = crate::backend::missing_chat(&query, &failure) {
                        self.desktop_view_error = None;
                        if self.forget_direct(id) {
                            self.notice(crate::tr!("Dieser Chat ist nicht mehr verfügbar."));
                        }
                        continue;
                    }
                    let error = crate::backend::snapshot_error(&failure);
                    if self
                        .desktop_view_error
                        .as_ref()
                        .is_none_or(|(q, e)| q != &query || e != &error)
                    {
                        self.notice_error(error.clone());
                    }
                    self.desktop_view_error = Some((query, error));
                }
                Event::Instances(result) => match result {
                    Ok(v) => {
                        self.instances = v;
                        self.instance_error = None;
                    }
                    Err(e) => {
                        self.instances.clear();
                        self.instance_error = Some(e);
                    }
                },
                Event::Clients(result) => match result {
                    Ok(clients) => {
                        self.clients = clients;
                        self.client_error = None;
                    }
                    Err(error) => {
                        self.client_error = Some(error);
                        self.clients.clear();
                    }
                },
                Event::UnreadNotifications(result, append) => {
                    self.unread_notifications_loading = false;
                    match result {
                        Ok(page) => {
                            self.unread = page.unread;
                            if !append {
                                self.unread_notifications.clear();
                            }
                            for notification in page.entries {
                                if !self
                                    .unread_notifications
                                    .iter()
                                    .any(|n| n.id == notification.id)
                                {
                                    self.unread_notifications.push(notification);
                                }
                            }
                            self.unread_notifications.truncate(500);
                            self.unread_notifications_before = page.next_before;
                        }
                        Err(error) => {
                            self.record_gui_log(Severity::Error, error);
                            self.notice_error(crate::tr!(
                                "Benachrichtigungen konnten nicht geladen werden."
                            ));
                        }
                    }
                }
                Event::Notifications(result, append) => self.receive_notifications(result, append),
                Event::Events(result) => {
                    self.events_loading = false;
                    match result {
                        Ok(p) => {
                            self.event_cursor = p.next_cursor;
                            for event in p.events {
                                self.events.push(event);
                            }
                        }
                        Err(e) => self.notice_error(e),
                    }
                }
                Event::Request(id, result) => self.receive_request(id, result),
                Event::OverviewArchive(root, request, result) => {
                    crate::overview::receive_activity(self, root, request, result);
                }
                Event::SessionQuestions(root, ids, result) => {
                    self.receive_session_questions(root, ids, result)
                }
                Event::Archive(id, request, mode, result) => {
                    self.receive_archive(id, request, mode, result)
                }
                Event::QuestionImage(server, question, result) if server == self.server => {
                    let pending = self.settings.pending.iter().any(|r| {
                        r.server == server && r.path == format!("/v1/questions/{question}/answer")
                    });
                    if !pending
                        && self.snapshot.as_ref().is_some_and(|s| {
                            s.questions
                                .iter()
                                .any(|q| q.id == question && crate::model::needs_answer(q))
                        })
                    {
                        match result {
                            Ok(image) => {
                                if let Some(draft) =
                                    self.settings.question_drafts.iter_mut().find(|draft| {
                                        draft.server == server && draft.question == question
                                    })
                                {
                                    draft.images.push(image);
                                    if let Err(error) = validate_images(&draft.images) {
                                        draft.images.pop();
                                        self.notice_error(error);
                                    } else {
                                        self.settings_dirty = true;
                                    }
                                }
                            }
                            Err(error) => self.notice_error(error),
                        }
                    }
                }
                Event::QuestionClipboardImage(server, question, jpeg, original)
                    if server == self.server =>
                {
                    self.receive_question_clipboard(server, question, jpeg, original);
                }
                Event::QuestionClipboardImage(..) => {}
                Event::QuestionImage(..) => {}
                Event::AttachmentPreparing(target, import, name) => {
                    if let Some(task) = self.attachment_task(target) {
                        task.preparing_attachments.insert(import, name);
                    }
                }
                Event::AttachmentPrepared(target, import, result) => {
                    if let Some(task) = self.attachment_task(target) {
                        task.preparing_attachments.remove(&import);
                    }
                    self.receive_attachment(target, result);
                }
                Event::Attachment(target, result) => self.receive_attachment(target, result),
                Event::ProjectSyncStatus(project, request, view) => {
                    crate::project_sync_view::receive_status(self, project, request, view);
                }
                Event::Statistics(target, request, result) => {
                    crate::statistics::receive(self, target, request, result)
                }
                Event::StatisticsChanged(id) => crate::statistics::changed(self, &id),
                Event::SessionDataChanged(event) => {
                    if let Some(event) = event.as_ref().filter(|e| e.kind == "ticket.updated") {
                        self.receive_live_intent(event);
                    }
                    self.mcp_settings.changed(event.as_ref());
                    self.archive_event(event.as_ref());
                    crate::intent_history_view::changed(self, event.as_ref());
                    crate::tab_activity::changed(self, event.as_ref());
                    crate::views::subagents_changed(self, event.as_ref());
                }
                Event::ReleaseChanged(event) => crate::releases::changed(self, &event),
                Event::ModelSettingsChanged(kind, id) => {
                    crate::model_settings::changed(self, &kind, &id)
                }
                Event::GlobalModels(boot, data) => {
                    crate::model_settings::receive_global(self, boot, *data)
                }
                Event::ProviderUsage(request, rows) => {
                    crate::ai_providers::receive(self, request, rows)
                }
                Event::TabStatus(request, statuses) => {
                    crate::tab_activity::receive(self, request, statuses);
                }
                Event::IntegrationPage(project, revision, result) => {
                    crate::project_sync_view::receive_integrations(self, project, revision, result);
                }
                Event::LocalCopyFolder(project, path) => {
                    if self
                        .local_copy_picker
                        .as_ref()
                        .is_some_and(|(_, id)| *id == project)
                    {
                        if let (Some((server, _)), Some(path)) =
                            (self.local_copy_picker.take(), path)
                        {
                            self.settings
                                .local_copies
                                .retain(|c| c.server != server || c.project != project);
                            self.settings
                                .local_copies
                                .push(crate::persistence::LocalCopy {
                                    import_existing: false,
                                    server: server.clone(),
                                    project,
                                    path,
                                });
                            self.backend.persist(self.settings.clone());
                            if self.server == server {
                                if self.local_copy_status.get(&project).is_some_and(|report| {
                                    !self.settings.local_copies.iter().any(|copy| {
                                        copy.project == project
                                            && copy.server == server
                                            && copy.path == report.path
                                    })
                                }) {
                                    self.local_copy_status.remove(&project);
                                }
                                self.clear_local_copy_error(project);
                                self.sync_details.refresh = true;
                                self.project_notice(
                                    ToastKind::Success,
                                    Some(project),
                                    crate::tr!("Lokaler Ordner zugeordnet."),
                                );
                            }
                        }
                    }
                }
                Event::Merger(project, result) => {
                    crate::project_merger_view::receive(self, project, result)
                }
                Event::MergerTask(project, id, intent, result) => {
                    crate::project_merger_view::receive_task(self, project, id, intent, result)
                }
                Event::LocalTargets(project, request, result) => {
                    crate::project_sync_view::receive_targets(self, project, request, result);
                }
                Event::LocalTarget(project, report) => {
                    let failed =
                        report.phase == factory_protocol::project_sync::TargetPhase::Unavailable;
                    let changed = self
                        .local_copy_status
                        .get(&project)
                        .is_none_or(|old| old.phase != report.phase);
                    self.local_copy_status.insert(project, report);
                    if failed && changed && !self.local_copy_error_toasts.contains_key(&project) {
                        let id = self.push_toast(ToastKind::Error, self.toast_logo(Some(project)),
                            crate::tr!("Lokale Kopie konnte nicht synchronisiert werden. Pfad, Dateirechte und Git-Zustand prüfen.").into());
                        self.local_copy_error_toasts.insert(project, id);
                    } else if self.local_copy_status.get(&project).is_some_and(|report| {
                        report.phase == factory_protocol::project_sync::TargetPhase::Current
                    }) {
                        self.clear_local_copy_error(project);
                    }
                }
                Event::LocalSyncFailure(project, error) => {
                    self.clear_local_copy_error(project);
                    let id = self.push_toast(
                        ToastKind::Error,
                        self.toast_logo(Some(project)),
                        error.clone(),
                    );
                    self.local_copy_error_toasts.insert(project, id);
                    let error = format!("Local checkout {project}: {error}");
                    if self
                        .action_errors
                        .last()
                        .is_none_or(|(_, old)| old != &error)
                    {
                        self.action_errors.push((crate::overview::now_ms(), error));
                        if self.action_errors.len() > 50 {
                            self.action_errors.remove(0);
                        }
                    }
                }
                Event::TaskHistory(dialog, before, result) => {
                    if let Some(Dialog::Task(task) | Dialog::IntentHistory { task, .. }) =
                        &mut self.dialog
                    {
                        if task.id == dialog {
                            task.receive_history(before, result);
                        }
                    }
                }
                Event::TaskPayload(id, revision, request, result) => {
                    self.receive_task_payload(id, revision, request, result)
                }
                Event::IntentContext(id, result) => self.receive_intent_context(id, result),
                Event::IntentDocument(id, result) => match result {
                    Ok(document) => {
                        crate::intent_history_view::receive_document(self, id, *document)
                    }
                    Err(error) => self.receive_intent_context(id, Err(error)),
                },
                Event::IntentPhaseRefresh(id, result) => {
                    self.receive_intent_phase_refresh(id, result)
                }
                Event::NotificationRead(_, _) => continue,
                Event::SessionExecution(root, id, result) => {
                    self.receive_session_execution(root, id, result)
                }
                Event::SessionContext(root, before, result) => {
                    self.receive_session_context(root, before, result)
                }
                Event::IntentArchivePage(request, result) => {
                    if let Some(error) = self.intent_archive.receive(
                        request,
                        result,
                        &self.confirmed_intent_deletions,
                    ) {
                        self.record_gui_log(Severity::Error, format!("Intent archive: {error}"));
                        self.notice_error(crate::tr!("Intent-Archiv konnte nicht geladen werden."));
                    }
                }
                Event::OpenArchivedIntent(request, result) => {
                    let Some((_, id, project, origin)) = self
                        .opening_archived_intent
                        .filter(|open| open.0 == request)
                    else {
                        continue;
                    };
                    self.opening_archived_intent = None;
                    if self.confirmed_intent_deletions.contains(&id) {
                        continue;
                    }
                    match result {
                        Ok(ticket) if ticket.id == id && ticket.project_id == project => {
                            self.remember_task_payload(ticket);
                            if origin.active(self, project) {
                                self.view_intent(id);
                            }
                        }
                        result => {
                            if let Err(error) = result {
                                self.record_gui_log(
                                    Severity::Error,
                                    format!("Archived intent {id}: {error}"),
                                );
                            }
                            self.notice_error(crate::tr!(
                                "Archivierter Intent konnte nicht geöffnet werden."
                            ));
                        }
                    }
                }
                Event::Preview(key, result, elapsed) => {
                    crate::render_profile::worker_timing("image.decode_worker", elapsed);
                    self.receive_preview(key, result);
                }
                Event::Saved(result) => match result {
                    Ok(v) => self.notice_success(crate::tr!("Gespeichert: {v}", v = v)),
                    Err(e) => self.notice_error(e),
                },
                Event::LocalRunners(report) => self.receive_local_runners(report),
                Event::RunnerStartupError(id, attempt, message) => {
                    if let Some(crate::local_runners::Startup::Waiting { since, error, .. }) = self
                        .local_runners
                        .iter_mut()
                        .find(|r| r.id == id)
                        .and_then(|r| r.startup.as_mut())
                    {
                        if *since == attempt {
                            *error = Some(message);
                        }
                    }
                }
                Event::LocalProgress(step) => {
                    if let Some(progress) = &mut self.local_startup {
                        progress.advance(step);
                    }
                }
                Event::Local(result) => self.receive_local(result),
                Event::Access(result) => {
                    self.access = result.ok();
                }
                Event::History(result) => {
                    self.events_loading = false;
                    match result {
                        Ok(p) => {
                            self.events.initialized = true;
                            self.event_before = p.next_before;
                            for event in p.events {
                                self.event_cursor = self.event_cursor.max(event.sequence);
                                self.events.push(event);
                            }
                        }
                        Err(e) => self.notice_error(e),
                    }
                }
            }
        }
        if !cfg!(test) && self.take_due_local_runner_restore(Instant::now()) {
            self.manage_local_runners(crate::local_runners::Action::Restore);
        }
        crate::project_settings::advance_background(self);
    }
}
