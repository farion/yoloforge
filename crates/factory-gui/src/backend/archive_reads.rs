use super::*;

impl Backend {
    pub fn reconcile(&self, id: u64, method: String, path: String, body: Value) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            if matches!(method.as_str(), "LOCAL_SSH_SAVE" | "RUNNER_HELPER") {
                sender.send(Event::Request(id, crate::operations::reconcile(&method, &path, &body).await));
                return;
            }
            if oauth_completion_path(&method, &path) {
                sender.send(Event::Request(id, oauth_completion_status(&client, &path, &body).await));
                return;
            }
            if method == "POST" && path.starts_with("/v1/devices/") && path.ends_with("/revoke") {
                match client.management_request_detailed("GET", "/v1/devices", &Value::Null).await {
                    Ok(value) => {
                        let target = path.trim_start_matches("/v1/devices/").trim_end_matches("/revoke");
                        match value.as_array().and_then(|devices| devices.iter().find(|d| d["id"] == target)) {
                            Some(device) if device["revoked"] == true => {
                                sender.send(Event::Request(id, Ok(device.clone())));
                                return;
                            }
                            Some(device) if device["revoked"] == false => {}
                            _ => {
                                sender.send(Event::Request(id, Err(Failure { message: "Device missing from revocation status read".into(), uncertain: true })));
                                return;
                            }
                        }
                    }
                    Err(error) => {
                        sender.send(Event::Request(id, Err(error.into())));
                        return;
                    }
                }
            }
            if method == "DELETE" && path.starts_with("/v1/projects/") && path.contains("/releases/") {
                let observation = client.management_request_detailed("GET", &path, &Value::Null).await;
                match observation {
                    Ok(value) => {
                        use factory_protocol::releases::{Detail, Status};
                        let run = serde_json::from_value::<Detail>(value).ok().map(|detail| detail.release);
                        match run.filter(|run| path == format!("/v1/projects/{}/releases/{}", run.project, run.id)) {
                            Some(run) if run.cancel_requested || run.status != Status::Running => {
                                sender.send(Event::Request(id, Ok(Value::Null)));
                                return;
                            }
                            Some(_) => {} // The exact run is active and has no cancel flag yet.
                            None => {
                                sender.send(Event::Request(id, Err(Failure { message: "Invalid release cancellation receipt".into(), uncertain: true })));
                                return;
                            }
                        }
                    }
                    Err(error) => {
                        sender.send(Event::Request(id, Err(error.into())));
                        return;
                    }
                }
            }
            if method == "POST" && path.starts_with("/v1/projects/") && path.ends_with("/releases") {
                if let Some(run) = body["request_id"].as_str() {
                    let detail = format!("{path}/{run}");
                    match client.management_request_detailed("GET", &detail, &Value::Null).await {
                        Ok(value) => {
                            sender.send(Event::Request(id, Ok(value["release"].clone())));
                            return;
                        }
                        Err(error) if matches!(&error.error, ClientError::Http { status, .. } if status.as_u16() == 404) => {}
                        Err(error) => {
                            sender.send(Event::Request(id, Err(error.into())));
                            return;
                        }
                    }
                }
            }
            sender.send(Event::Request(id, perform_request(&client, &method, &path, &body).await));
        });
    }

    pub fn durable_request(
        &self,
        id: u64,
        settings: crate::persistence::Settings,
        method: String,
        path: String,
        body: Value,
    ) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        let _ = self.storage_tx.send(StorageWrite {
            sender: self.sender(),
            settings,
            request: Some(DurableRequest {
                id,
                client,
                online: self.shared.borrow().reads.online.subscribe(),
                sender,
                method,
                path,
                body,
            }),
            ack: None,
        });
    }

    pub fn events(&self, after: u64) {
        let Some(c) = self.client.clone() else {
            return;
        };
        let s = self.sender();
        self.spawn_connected(async move {
            s.send(Event::Events(
                c.management_request(
                    "GET",
                    &format!("/v1/desktop/events?after={after}"),
                    &Value::Null,
                )
                .await
                .map_err(|e| e.to_string())
                .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string())),
            ));
        });
    }

    pub fn task_payload(&self, id: TicketId, revision: Revision, request: u64) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            sender.send(Event::TaskPayload(
                id,
                revision,
                request,
                client.task_payload(id).await.map_err(|e| e.to_string()),
            ));
        });
    }

    pub fn cancel_intent_archive_read(&mut self) {
        self.intent_archive_read = None;
    }

    pub fn intent_archive_page(
        &mut self,
        project: ProjectId,
        query: IntentArchiveQuery,
        request: u64,
    ) -> bool {
        let Some(client) = self.client.clone() else {
            return false;
        };
        let sender = self.sender();
        self.intent_archive_read = Some(AbortTask(self.spawn_connected(async move {
            sender.send(Event::IntentArchivePage(
                request,
                client
                    .intent_archive(project, &query)
                    .await
                    .map_err(|error| error.to_string()),
            ));
        })));
        true
    }

    pub fn open_archived_intent(&self, id: TicketId, request: u64) -> bool {
        let Some(client) = self.client.clone() else {
            return false;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            sender.send(Event::OpenArchivedIntent(
                request,
                client
                    .task_payload(id)
                    .await
                    .map_err(|error| error.to_string()),
            ));
        });
        true
    }

    pub fn task_history(&self, dialog: RequestId, ticket: TicketId, before: Option<u64>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            let mut path = format!("/v1/tasks/{ticket}/history");
            if let Some(before) = before {
                path.push_str(&format!("?before={before}"));
            }
            let result = client
                .management_request("GET", &path, &Value::Null)
                .await
                .map_err(|e| e.to_string())
                .and_then(|value| serde_json::from_value(value).map_err(|e| e.to_string()));
            sender.send(Event::TaskHistory(dialog, before, result));
        });
    }

    pub fn history(&self, before: Option<u64>) {
        let Some(c) = self.client.clone() else {
            return;
        };
        let s = self.sender();
        self.spawn_connected(async move {
            let path = before.map_or_else(
                || "/v1/events/history".to_string(),
                |v| format!("/v1/events/history?before={v}"),
            );
            s.send(Event::History(
                c.management_request("GET", &path, &Value::Null)
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string())),
            ));
        });
    }

    pub fn notification_head(&self) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        let epoch = self.notification_epoch();
        self.spawn_connected(async move {
            sender.send(Event::NotificationRead(
                epoch,
                Box::new(Event::Notifications(
                    client.notifications(None).await.map_err(|e| e.to_string()),
                    false,
                )),
            ));
        });
    }

    pub fn unread_notifications(&self, before: Option<u64>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        let epoch = self.notification_epoch();
        self.spawn_connected(async move {
            sender.send(Event::NotificationRead(
                epoch,
                Box::new(Event::UnreadNotifications(
                    client
                        .unread_notifications(before)
                        .await
                        .map_err(|e| e.to_string()),
                    before.is_some(),
                )),
            ));
        });
    }

    pub(crate) fn workspace_image_source(
        &self,
        command: CommandId,
        target: String,
    ) -> crate::image_viewer::Source {
        crate::image_viewer::Source::Workspace {
            client: self.client.clone(),
            runtime: self.runtime.handle().clone(),
            command,
            target,
        }
    }

    pub(crate) fn file_preview(
        &self,
        ctx: egui::Context,
        command: CommandId,
        target: String,
        result: crate::conversation::FilePreviewResult,
    ) {
        let Some(client) = self.client.clone() else {
            *result.lock().unwrap() = Some(Err(()));
            return;
        };
        self.spawn_connected(async move {
            let preview = client
                .file_preview(
                    command,
                    &factory_protocol::file_preview::Request {
                        target,
                        offset: None,
                        version: None,
                    },
                )
                .await
                .map_err(|_| ());
            *result.lock().unwrap() = Some(preview);
            ctx.request_repaint();
        });
    }

    pub(crate) fn save_workspace_file(&self, command: CommandId, target: String) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            let result = async {
                let name = super::workspace_file::filename(&target).to_owned();
                let path = tokio::task::spawn_blocking(move || {
                    rfd::FileDialog::new().set_file_name(name).save_file()
                })
                .await?;
                let Some(path) = path else {
                    return Ok::<_, anyhow::Error>(crate::tr!("Export abgebrochen").to_string());
                };
                let mut file = tempfile::NamedTempFile::new_in(
                    path.parent().unwrap_or(std::path::Path::new(".")),
                )?;
                super::workspace_file::download(&client, command, &target, &mut file, u64::MAX)
                    .await?;
                file.as_file().sync_all()?;
                file.persist(&path).map_err(|e| e.error)?;
                Ok(path.display().to_string())
            }
            .await;
            sender.send(Event::Saved(result.map_err(|e| e.to_string())));
        });
    }

    pub(crate) fn glb_preview(
        &self,
        ctx: egui::Context,
        command: CommandId,
        target: String,
    ) -> crate::glb_preview::Handle {
        let (mut send, receive) = tokio::sync::oneshot::channel();
        let client = self.client.clone();
        self.spawn_connected(async move {
            let load = async {
                let client =
                    client.ok_or_else(|| anyhow::anyhow!("{}", crate::tr!("Nicht verbunden")))?;
                let mut bytes = Vec::new();
                super::workspace_file::download(
                    &client,
                    command,
                    &target,
                    &mut bytes,
                    64 * 1024 * 1024,
                )
                .await?;
                tokio::task::spawn_blocking(move || crate::glb_preview::decode(bytes)).await?
            };
            tokio::select! {
                _ = send.closed() => (),
                loaded = load => {
                    if send.send(loaded).is_ok() { ctx.request_repaint(); }
                }
            }
        });
        crate::glb_preview::Handle::loading(receive)
    }

    pub fn archive(&self, id: CommandId, mode: ArchiveRead, request: u64, versions: bool) {
        let Some(c) = self.client.clone() else {
            return;
        };
        let s = self.sender();
        self.spawn_connected(async move {
            let result = read_session_archive(mode, |after, before| {
                let c = &c;
                async move {
                    if versions {
                        c.archive_window(id, after, before).await
                    } else {
                        c.conversation_window(id, after, before).await
                    }
                    .map_err(|e| e.to_string())
                }
            })
            .await;
            s.send(Event::Archive(id, request, mode, result.map(Box::new)));
        });
    }

    pub fn overview_archive(
        &self,
        execution: CommandId,
        request: u64,
        commands: Vec<CommandId>,
        known: Vec<(CommandId, u64)>,
    ) -> bool {
        let Some(client) = self.client.clone() else {
            return false;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            let result = async {
                if commands.iter().copied().eq(known.iter().map(|(id, _)| *id)) {
                    // Idle turns often have nothing new. Check the cursors before
                    // reading and projecting another full transcript window.
                    let mut unchanged = Vec::new();
                    for (id, sequence) in known {
                        let window = client.conversation_window(id, Some(sequence), None).await?;
                        if window.latest_sequence != sequence {
                            break;
                        }
                        unchanged.push((id, window));
                    }
                    if unchanged.len() == commands.len() {
                        return Ok(unchanged);
                    }
                }
                let mut windows = Vec::new();
                for command in commands {
                    windows.push((
                        command,
                        client.conversation_window(command, None, None).await?,
                    ));
                }
                Ok(windows)
            }
            .await;
            sender.send(Event::OverviewArchive(
                execution,
                request,
                result.map_err(|e: ClientError| e.to_string()),
            ));
        });
        true
    }
}
