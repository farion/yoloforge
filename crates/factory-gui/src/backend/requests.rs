use super::*;

impl Backend {
    pub(super) fn sender(&self) -> Sender {
        Sender {
            wake: self.wake.clone(),
            id: self.sender_id,
            tx: self.tx.clone(),
            ctx: self.ctx.clone(),
            generation: self.generation,
            local_readers: None,
        }
    }

    pub fn context(&self) -> &egui::Context {
        &self.ctx
    }

    pub fn request(&self, id: u64, method: String, path: String, body: Value) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            sender.send(Event::Request(
                id,
                perform_request(&client, &method, &path, &body).await,
            ));
        });
    }

    pub(crate) fn values_request(
        &self,
        method: &'static str,
        path: String,
        body: Value,
    ) -> Option<tokio::sync::oneshot::Receiver<Result<Value, Failure>>> {
        let client = self.client.clone()?;
        let ctx = self.ctx.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.spawn_connected(async move {
            let _ = tx.send(perform_request(&client, method, &path, &body).await);
            ctx.request_repaint();
        });
        Some(rx)
    }

    pub(crate) fn tab_status(&self, tabs: Vec<desktop_reads::TabStatusTarget>, request: u64) {
        #[cfg(test)]
        if self.manual_snapshots {
            return;
        }
        use factory_protocol::desktop_reads::{TabStatus, TabStatusQuery, PAGE_SIZE};
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            let mut statuses = Vec::new();
            for batch in tabs.chunks(PAGE_SIZE) {
                let body = serde_json::json!(TabStatusQuery {
                    tabs: batch.to_vec()
                });
                if let Ok(value) =
                    perform_request(&client, "POST", "/v1/desktop/tab-status", &body).await
                {
                    if let Ok(rows) = serde_json::from_value::<Vec<TabStatus>>(value) {
                        if rows.len() == batch.len() {
                            statuses.extend(batch.iter().copied().zip(rows));
                        }
                    }
                }
            }
            sender.send(Event::TabStatus(request, statuses));
        });
    }

    pub(crate) fn project_sync_status(&self, project: ProjectId, request: u64, compare: bool) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            let path = format!("/v1/projects/{project}/sync-status?compare={compare}");
            let view = perform_request(&client, "GET", &path, &Value::Null)
                .await
                .ok()
                .and_then(|value| serde_json::from_value(value).ok());
            sender.send(Event::ProjectSyncStatus(project, request, view));
        });
    }

    pub(crate) fn statistics(&self, target: crate::statistics::Target, request: RequestId) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            let result = perform_request(&client, "GET", &target.path(), &Value::Null)
                .await
                .map_err(|error| error.message)
                .and_then(|value| serde_json::from_value(value).map_err(|error| error.to_string()));
            sender.send(Event::Statistics(target, request, result));
        });
    }

    pub(crate) fn integrations(&self, project: ProjectId, revision: u64) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            let path = format!("/v1/projects/{project}/integrations?pending_only=true");
            let result = perform_request(&client, "GET", &path, &Value::Null)
                .await
                .and_then(decode_integration);
            sender.send(Event::IntegrationPage(project, revision, result));
        });
    }

    pub(crate) fn local_targets(&self, project: ProjectId, request: u64, after: Option<String>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            let mut path = format!("/v1/projects/{project}/local-targets");
            if let Some(after) = after {
                path.push_str(&format!("?after={after}"));
            }
            let result = perform_request(&client, "GET", &path, &Value::Null)
                .await
                .and_then(|value| {
                    serde_json::from_value(value).map_err(|e| Failure {
                        message: e.to_string(),
                        uncertain: false,
                    })
                });
            sender.send(Event::LocalTargets(project, request, result));
        });
    }

    pub(crate) fn choose_local_copy(&self, project: ProjectId) {
        #[cfg(test)]
        if self.manual_snapshots {
            return;
        }
        // This is a local action. The app retains the originating server even if
        // the connection changes while the system picker is open.
        let mut sender = self.sender();
        sender.generation = u64::MAX;
        crate::native_dialog::spawn(move || {
            let folder = rfd::FileDialog::new()
                .pick_folder()
                .and_then(|path| path.into_os_string().into_string().ok());
            sender.send(Event::LocalCopyFolder(project, folder));
        });
    }

    pub(crate) fn project_merger_page(
        &self,
        project: ProjectId,
        requests: Vec<RequestId>,
        git_before: Option<u64>,
        git_integration: Option<u64>,
        intent: Option<TicketId>,
    ) {
        self.project_merger_read(project, requests, git_before, git_integration, None, intent);
    }

    pub(crate) fn project_merger_tasks(
        &self,
        project: ProjectId,
        requests: Vec<RequestId>,
        git_before: Option<u64>,
        tasks_before: Option<u64>,
    ) {
        self.project_merger_read(project, requests, git_before, None, tasks_before, None);
    }

    pub(super) fn project_merger_read(
        &self,
        project: ProjectId,
        requests: Vec<RequestId>,
        git_before: Option<u64>,
        git_integration: Option<u64>,
        tasks_before: Option<u64>,
        intent: Option<TicketId>,
    ) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let sender = self.sender();
        self.spawn_connected(async move {
            let result = perform_request(
                &client,
                "POST",
                &format!("/v1/projects/{project}/merger/open"),
                &serde_json::json!(project_sync::MergerQuery {
                    requests,
                    git_before,
                    timeline: true,
                    git_integration,
                    tasks_before
                }),
            )
            .await
            .and_then(|value| {
                serde_json::from_value(value).map_err(|e| Failure {
                    message: e.to_string(),
                    uncertain: false,
                })
            });
            sender.send(match git_integration {
                Some(id) => Event::MergerTask(project, id, intent, result),
                None => Event::Merger(project, result),
            });
        });
    }
}
