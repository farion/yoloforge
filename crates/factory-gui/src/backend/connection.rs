use super::*;

impl Backend {
    pub(crate) fn project_window(&self, ctx: egui::Context, project: ProjectId) -> Self {
        let (tx, rx) = mpsc::channel();
        let (desktop_scope, _) = tokio::sync::watch::channel(desktop_reads::ViewQuery {
            project: Some(project),
            navigation_project: Some(project),
            ..Default::default()
        });
        let mut backend = Self {
            wake: Default::default(),
            external_files: self.external_files.clone(),
            sender_id: RequestId::new(),
            runtime: self.runtime.clone(),
            shared: self.shared.clone(),
            connection_revision: 0,
            tx,
            rx,
            ctx,
            client: None,
            desktop_id: None,
            connection: None,
            intent_archive_read: None,
            desktop_scope,
            desktop_pending: false,
            generation: 0,
            notification_epoch: self.notification_epoch.clone(),
            storage_tx: self.storage_tx.clone(),
            #[cfg(test)]
            manual_snapshots: self.manual_snapshots,
        };
        backend.sync_connection();
        backend
    }

    pub(crate) fn connection_changed(&self) -> bool {
        self.connection_revision != self.shared.borrow().revision
    }

    pub(crate) fn sync_connection(&mut self) -> bool {
        let shared = self.shared.borrow();
        if self.connection_revision == shared.revision {
            return false;
        }
        self.connection_revision = shared.revision;
        self.client = shared.client.clone();
        self.desktop_id = shared.desktop_id;
        drop(shared);
        self.generation += 1;
        self.cancel_intent_archive_read();
        if let Some(task) = self.connection.take() {
            task.abort();
        }
        if let Some(client) = self.client.clone() {
            self.start_reads(client);
        }
        true
    }

    pub(crate) fn notification_epoch(&self) -> u64 {
        self.notification_epoch
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    pub(crate) fn invalidate_notification_reads(&self) {
        self.notification_epoch
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn new(ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let (desktop_scope, _) =
            tokio::sync::watch::channel(factory_protocol::desktop_reads::ViewQuery::default());
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(3)
            .enable_all()
            .build()
            .expect("Tokio runtime");
        let (storage_tx, mut storage_rx) = tokio::sync::mpsc::unbounded_channel::<StorageWrite>();
        runtime.spawn(async move {
            while let Some(write) = storage_rx.recv().await {
                let result = tokio::task::spawn_blocking(move || crate::persistence::save_settings(&write.settings))
                    .await.context(crate::tr!("Schreibaufgabe für desktop.json wurde abgebrochen"))
                    .and_then(|result| result.context(crate::tr!("desktop.json konnte nicht gespeichert werden")));
                if let Some(ack) = write.ack {
                    if ack.send(result).is_ok() { write.sender.wake.send(&write.sender.ctx); }
                    continue;
                }
                if let Some(mut request) = write.request {
                    if result.is_ok() {
                        tokio::spawn(async move {
                            if request.online.wait_for(|ready| *ready).await.is_ok() {
                                request.sender.send(Event::Request(request.id,
                                    perform_request(&request.client, &request.method, &request.path, &request.body).await));
                            }
                        });
                    } else if let Err(error) = result {
                        let message = format!("{} {error:#}", crate::tr!("Nicht gesendet: lokales Anfragejournal konnte nicht gespeichert werden."));
                        request.sender.send(Event::Request(request.id, Err(Failure { message, uncertain: false })));
                    }
                } else if let Err(error) = result {
                    let message = format!("{} {error:#}", crate::tr!("Lokales Speichern fehlgeschlagen. Entwurf vor dem Beenden sichern."));
                    write.sender.send(Event::Saved(Err(message)));
                }
            }
        });
        Self {
            wake: Default::default(),
            sender_id: RequestId::new(),
            runtime: std::sync::Arc::new(RuntimeGuard(Some(runtime))),
            external_files: Default::default(),
            shared: Default::default(),
            connection_revision: 0,
            tx,
            rx,
            ctx,
            client: None,
            desktop_id: None,
            connection: None,
            intent_archive_read: None,
            desktop_scope,
            desktop_pending: false,
            generation: 0,
            notification_epoch: Default::default(),
            storage_tx,
            #[cfg(test)]
            manual_snapshots: false,
        }
    }

    pub fn persist(&self, settings: crate::persistence::Settings) {
        let _ = self.storage_tx.send(StorageWrite {
            sender: self.sender(),
            settings,
            request: None,
            ack: None,
        });
    }

    /// Save a local preference without blocking the UI or applying it before confirmation.
    pub fn persist_confirmed(
        &self,
        settings: crate::persistence::Settings,
    ) -> mpsc::Receiver<anyhow::Result<()>> {
        let (tx, rx) = mpsc::channel();
        if let Err(error) = self.storage_tx.send(StorageWrite {
            sender: self.sender(),
            settings,
            request: None,
            ack: Some(tx),
        }) {
            if let Some(ack) = error.0.ack {
                let _ = ack.send(Err(anyhow::anyhow!(crate::tr!(
                    "Schreibdienst für desktop.json ist nicht verfügbar"
                ))));
            }
        }
        rx
    }

    pub fn flush(&self, settings: crate::persistence::Settings) -> anyhow::Result<()> {
        wait_for_settings_write(self.persist_confirmed(settings), Duration::from_secs(5))
    }

    pub fn connect(&mut self, server: &str, token: &str) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.is_connected(),
            crate::tr!("Bitte zuerst die bestehende Verbindung trennen.")
        );
        #[cfg(not(test))]
        let desktop_id = crate::persistence::desktop_client_id()?;
        #[cfg(test)]
        let desktop_id = if self.manual_snapshots {
            RequestId::new()
        } else {
            crate::persistence::desktop_client_id()?
        };
        let client = FactoryClient::new_desktop(server, token, desktop_id)?;
        {
            let mut shared = self.shared.borrow_mut();
            shared.revision += 1;
            shared.client = Some(client.clone());
            shared.desktop_id = Some(desktop_id);
            shared.reads = Default::default();
            self.connection_revision = shared.revision;
        }
        if let Some(task) = self.connection.take() {
            task.abort();
        }
        self.generation += 1;
        self.client = Some(client.clone());
        self.desktop_id = Some(desktop_id);
        self.start_reads(client);
        Ok(())
    }

    pub(super) fn start_reads(&mut self, client: FactoryClient) {
        #[cfg(test)]
        if self.manual_snapshots {
            return;
        }
        let sender = self.sender();
        let mut scope = self.desktop_scope.subscribe();
        let common = self.shared.borrow().reads.clone();
        self.connection = Some(self.runtime.spawn(async move {
            let mut live_presence = false;
            let mut snapshots = SnapshotStatus::default();
            let mut view_loaded = false;
            let (dirty_tx, mut dirty_rx) = tokio::sync::watch::channel(0_u64);
            let _subscription = common.subscribe(ReadSubscriber {
                sender: sender.clone(), scope: scope.clone(), dirty: dirty_tx,
            });
            let mut connected = common.online.subscribe();
            common.start_presence(&client);
            let mut first = true;
            let mut window=crate::scroll_window::Window::default();
            let mut search_query=String::new();
            let mut shared_metadata=shared_metadata::Shared::default();
            loop {
                if !*connected.borrow() || connected.has_changed().unwrap_or(true) {
                    if connected.wait_for(|ready| *ready).await.is_err() { break; }
                    first = true;
                }
                if !first {
                    let delay = snapshot_retry_delay(view_loaded,live_presence);
                    tokio::select! {
                        _ = connected.changed() => { first = true; continue; }
                        _ = scope.changed() => {},
                        _ = wait_for_snapshot(&mut dirty_rx,delay,Duration::from_millis(250)) => {},
                    }
                }
                first = false;
                let query = scope.borrow_and_update().clone();
                if query.q!=search_query {
                    search_query=query.q.clone();
                    tokio::select! {
                        _ = connected.changed() => { first = true; continue; }
                        _=tokio::time::sleep(Duration::from_millis(250))=>{},
                        changed=scope.changed()=>{
                            if changed.is_err() {break;}
                            first=true;
                            continue;
                        }
                    }
                }
                let request=shared_metadata.prepare(&query);
                dirty_rx.borrow_and_update();
                let result=tokio::select! {
                    biased;
                    _ = connected.changed() => { first = true; continue; }
                    result=read_desktop_view(&request, |request| {
                        let client = &client;
                        async move { client.desktop_view(&request).await }
                    })=>result,
                    changed=scope.changed()=>{
                        if changed.is_err() {break;}
                        first=true;
                        continue;
                    }
                };
                if *scope.borrow()!=query { first=true; continue; }
                let result=result.and_then(|(mut view,peer)| {
                    if shared_metadata.receive(&query,&mut view) {Ok((view,peer))}
                    else {Err(ClientError::InvalidResponse)}
                });
                match result {
                    Ok((view, peer)) => {
                        if !view.snapshot.server_capabilities.iter().any(|c| c == factory_core::INTENT_STATE_CAPABILITY) {
                            sender.send(Event::Snapshot(Err(crate::tr!("Für eindeutige Intent-Zustände ist ein Factory-Server-Update erforderlich. Aktualisiere den Server und verbinde dich erneut.").into())));
                            view_loaded = false;
                            continue;
                        }
                        if !view.snapshot.server_capabilities.iter().any(|c|c==factory_protocol::desktop_reads::SCROLL_CAPABILITY) {
                            sender.send(Event::Snapshot(Err(crate::tr!("Für automatische Listen ist ein Factory-Server-Update erforderlich.").into())));
                            view_loaded=false;
                            continue;
                        }
                        if *scope.borrow()!=query { first=true; continue; }
                         // Keep artwork out of the byte-bounded list response and
                         // resolve cache misses by global project ID, not view scope.
                          let mut view=window.receive(&query,view);
                          let mut project_details = tokio::select! {
                              _ = connected.changed() => { first = true; continue; }
                              details = common.project_details.lock() => details,
                              _ = scope.changed() => { first = true; continue; }
                          };
                         project_details.retain(|id, detail| view.snapshot.projects.iter()
                             .any(|p| p.id == *id && p.revision == detail.revision));
                         let selected = selected_project_for_view(&query, &view.snapshot.projects);
                          let missing = missing_project_details(&view, selected, &project_details);
                         let fetch = async {
                             for batch in missing.chunks(6) {
                                 let mut requests = tokio::task::JoinSet::new();
                                 for &id in batch {
                                     let client = client.clone();
                                      requests.spawn(async move { client.project(id).await });
                                 }
                                 while let Some(result) = requests.join_next().await {
                                     if let Ok(Ok(project)) = result { project_details.insert(project.id, project); }
                                 }
                             }
                         };
                         tokio::select! {
                             biased;
                             _ = connected.changed() => { first = true; continue; }
                             _ = fetch => {},
                             _ = scope.changed() => { first = true; continue; }
                         }
                          attach_project_details(&mut view.snapshot.projects,&project_details);
                          drop(project_details);
                        if *scope.borrow()!=query { first=true; continue; }
                         let snapshot = &mut view.snapshot;
                         snapshot.tickets=view.rows.iter().map(factory_protocol::desktop_reads::IntentRow::list_ticket).collect();
                        snapshots.succeeded();
                        view_loaded = true;
                        live_presence = snapshot.server_capabilities.iter()
                            .any(|capability| capability == DESKTOP_PRESENCE_CAPABILITY);
                         if !common.observe(snapshot, &client) { continue; }
                        sender.send(Event::SnapshotPeer(peer));
                          common.send_view(&sender,query.clone(),view,window.views());
                    }
                    Err(error) if snapshots.report_failure(&error) => {
                        view_loaded = false;
                          if matches!(&error, ClientError::Http { status, .. } if matches!(status.as_u16(), 401 | 403)) {
                              sender.send(Event::SnapshotAuthRejected(snapshot_error(&error)));
                          } else if common.has_presence() {
                              sender.send(Event::DesktopViewFailed(query, error));
                          } else {
                             sender.send(Event::Snapshot(Err(snapshot_error(&error))));
                        }
                    }
                    Err(_) => {
                        if *connected.borrow() {common.presence_changed.send_replace(());}
                        view_loaded = false;
                    }
                }
            }
        }));
    }

    pub fn is_connected(&self) -> bool {
        self.client.is_some()
    }

    pub fn set_desktop_scope(&mut self, query: factory_protocol::desktop_reads::ViewQuery) {
        let current = crate::scroll_window::scope(self.desktop_scope.borrow().clone());
        if current != query {
            self.desktop_pending = true;
            self.desktop_scope.send_replace(query);
        }
    }

    pub fn next_desktop_page(
        &mut self,
        next: Option<factory_protocol::desktop_reads::PageCursor>,
        sequence: Option<u64>,
    ) {
        if self.desktop_pending {
            return;
        }
        if next.is_none() && sequence.is_none() {
            return;
        }
        let mut query = self.desktop_scope.borrow().clone();
        query.reverse = false;
        query.before_key = next.as_ref().map(|c| c.sort_key);
        query.before_id = next.map(|c| c.id);
        query.before_sequence = sequence;
        self.desktop_pending = true;
        self.desktop_scope.send_replace(query);
    }

    pub fn previous_desktop_page(&mut self, previous: factory_protocol::desktop_reads::PageCursor) {
        if self.desktop_pending {
            return;
        }
        let mut query = self.desktop_scope.borrow().clone();
        query.reverse = true;
        if query.view == "infrastructure" {
            query.before_sequence = Some(previous.sort_key);
        } else {
            query.before_key = Some(previous.sort_key);
            query.before_id = Some(previous.id);
        }
        self.desktop_pending = true;
        self.desktop_scope.send_replace(query);
    }

    pub fn desktop_loaded(&mut self) {
        self.desktop_pending = false;
    }

    pub(crate) fn loading_more_desktop_rows(&self) -> bool {
        let query = self.desktop_scope.borrow();
        self.desktop_pending
            && !query.reverse
            && (query.before_id.is_some() || query.before_sequence.is_some())
    }

    pub fn revisit_desktop_page(&mut self, query: factory_protocol::desktop_reads::ViewQuery) {
        let current = self.desktop_scope.borrow().clone();
        if self.desktop_pending
            || current == query
            || crate::scroll_window::scope(current) != crate::scroll_window::scope(query.clone())
        {
            return;
        }
        self.desktop_pending = true;
        self.desktop_scope.send_replace(query);
    }

    pub fn desktop_query_is_current(
        &self,
        query: &factory_protocol::desktop_reads::ViewQuery,
    ) -> bool {
        *self.desktop_scope.borrow() == *query
    }

    pub(crate) fn desktop_scope_is_current(
        &self,
        query: &factory_protocol::desktop_reads::ViewQuery,
    ) -> bool {
        crate::scroll_window::scope(self.desktop_scope.borrow().clone())
            == crate::scroll_window::scope(query.clone())
    }

    pub fn intent_context(&self, id: TicketId, before: Option<u64>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            if before.is_none() {
                sender.send(Event::IntentDocument(
                    id,
                    client
                        .intent_document(id)
                        .await
                        .map(Box::new)
                        .map_err(|e| e.to_string()),
                ));
            } else {
                sender.send(Event::IntentContext(
                    id,
                    client
                        .intent_context(id, before)
                        .await
                        .map_err(|e| e.to_string()),
                ));
            }
        });
    }

    pub fn refresh_intent_phases(&self, id: TicketId) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            sender.send(Event::IntentPhaseRefresh(
                id,
                client
                    .intent_context(id, None)
                    .await
                    .map(Box::new)
                    .map_err(|e| e.to_string()),
            ));
        });
    }

    pub fn session_context(&self, root: CommandId, before: Option<u64>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            sender.send(Event::SessionContext(
                root,
                before,
                client
                    .session_context(root, before)
                    .await
                    .map_err(|e| e.to_string()),
            ));
        });
    }

    pub fn session_questions(&self, root: CommandId, ids: Vec<QuestionId>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            let result = client
                .management_request(
                    "POST",
                    "/v1/questions/details",
                    &serde_json::json!(desktop_reads::QuestionDetailQuery { ids: ids.clone() }),
                )
                .await
                .map_err(|e| e.to_string())
                .and_then(|value| serde_json::from_value(value).map_err(|e| e.to_string()));
            sender.send(Event::SessionQuestions(root, ids, result));
        });
    }

    pub fn session_execution(&self, root: CommandId, id: CommandId) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            sender.send(Event::SessionExecution(
                root,
                id,
                client
                    .command_execution_context(id)
                    .await
                    .map(|context| context.command)
                    .map_err(|e| e.to_string()),
            ));
        });
    }

    pub fn disconnect(&mut self) {
        {
            let mut shared = self.shared.borrow_mut();
            shared.local_sync = None;
            shared.local_copies.clear();
            shared.client = None;
            shared.desktop_id = None;
            shared.reads = Default::default();
            shared.revision += 1;
            self.connection_revision = shared.revision;
        }
        self.desktop_pending = false;
        self.desktop_scope.send_replace(Default::default());
        self.cancel_intent_archive_read();
        if let Some(task) = self.connection.take() {
            task.abort();
        }
        self.client = None;
        self.desktop_id = None;
        // Ignore already queued responses from the previous connection.
        self.generation += 1;
    }
}
