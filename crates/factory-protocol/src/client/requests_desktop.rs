//! Desktop projections, notifications, administration and archive transport.
use super::*;

impl FactoryClient {
    pub async fn desktop_snapshot(&self) -> Result<Snapshot, ClientError> {
        self.desktop_snapshot_with_peer()
            .await
            .map(|(snapshot, _)| snapshot)
    }

    /// The HTTP peer address, not the server's address behind a proxy or tunnel.
    pub async fn desktop_snapshot_with_peer(
        &self,
    ) -> Result<(Snapshot, Option<std::net::IpAddr>), ClientError> {
        self.read_desktop_snapshot(false).await
    }

    pub async fn paged_desktop_snapshot(
        &self,
    ) -> Result<(Snapshot, Option<std::net::IpAddr>), ClientError> {
        self.read_desktop_snapshot(true).await
    }

    pub async fn intent_archive(
        &self,
        project: ProjectId,
        query: &IntentArchiveQuery,
    ) -> Result<IntentArchivePage, ClientError> {
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/desktop/projects/{project}/intent-archive",
                    self.base
                ))
                .query(query)
                .timeout(Duration::from_secs(15))
                .send()
                .await,
        )
        .await
    }

    pub async fn intent_list(
        &self,
        project: ProjectId,
        query: &desktop_reads::IntentQuery,
    ) -> Result<desktop_reads::IntentPage, ClientError> {
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/desktop/projects/{project}/intents",
                    self.base
                ))
                .query(query)
                .send()
                .await,
        )
        .await
    }

    pub async fn intent_list_counts(
        &self,
        project: ProjectId,
    ) -> Result<desktop_reads::IntentCounts, ClientError> {
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/desktop/projects/{project}/intent-counts",
                    self.base
                ))
                .send()
                .await,
        )
        .await
    }

    pub async fn intent_context(
        &self,
        ticket: TicketId,
        before: Option<u64>,
    ) -> Result<desktop_reads::IntentContext, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/desktop/intents/{ticket}/context", self.base))
                .query(
                    &before
                        .map(|before| [("before", before)])
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>(),
                )
                .send()
                .await,
        )
        .await
    }

    pub async fn intent_document(
        &self,
        ticket: TicketId,
    ) -> Result<desktop_reads::IntentDocument, ClientError> {
        let cached = self.intent_documents.get(&ticket);
        let mut request = self
            .http
            .get(format!("{}/v1/desktop/intents/{ticket}/context", self.base))
            .query(&[("complete", true)]);
        if let Some((tag, _, _)) = &cached {
            request = request.header(reqwest::header::IF_NONE_MATCH, tag);
        }
        let response = request.send().await;
        if response
            .as_ref()
            .is_ok_and(|r| r.status() == reqwest::StatusCode::NOT_MODIFIED)
        {
            return cached
                .map(|(_, doc, _)| (*doc).clone())
                .ok_or(ClientError::InvalidResponse);
        }
        let tag = response
            .as_ref()
            .ok()
            .and_then(|r| r.headers().get(reqwest::header::ETAG))
            .cloned();
        let (document, size) =
            Self::decode_sized::<desktop_reads::IntentDocument>(response).await?;
        if !document.is_complete() || document.payload.id != ticket {
            return Err(ClientError::InvalidResponse);
        }
        if let Some(tag) = tag {
            if size
                <= self
                    .intent_documents
                    .policy()
                    .max_capacity()
                    .unwrap_or_default() as usize
            {
                self.intent_documents.insert(
                    ticket,
                    (tag, std::sync::Arc::new(document.clone()), size as u32),
                );
            }
        }
        Ok(document)
    }

    pub async fn desktop_view(
        &self,
        query: &desktop_reads::ViewQuery,
    ) -> Result<(desktop_reads::ViewResponse, Option<std::net::IpAddr>), ClientError> {
        // Never fall back to the legacy full snapshot.
        let response = self
            .http
            .post(format!("{}/v1/desktop/view", self.base))
            .json(query)
            .timeout(Duration::from_secs(15))
            .send()
            .await;
        let peer = response
            .as_ref()
            .ok()
            .and_then(reqwest::Response::remote_addr)
            .map(|addr| addr.ip());
        let mut response = match response {
            Ok(response) if response.status().is_success() => response,
            Err(error) if error.is_timeout() => return Err(ClientError::DesktopSnapshotTimeout),
            other => return Self::decode(other).await.map(|view| (view, peer)),
        };
        let limit = desktop_reads::view_response_limit(&query.view);
        if limit.is_some_and(|limit| {
            response
                .content_length()
                .is_some_and(|size| size > limit as u64)
        }) {
            return Err(ClientError::DesktopReadTooLarge);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(ClientError::request)? {
            if limit.is_some_and(|limit| chunk.len() > limit.saturating_sub(body.len())) {
                return Err(ClientError::DesktopReadTooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        validate_intent_state_envelope(&body)?;
        let view = serde_json::from_slice(&body).map_err(|_| ClientError::InvalidResponse)?;
        Ok((view, peer))
    }

    pub async fn desktop_project_detail(&self, id: ProjectId) -> Result<Project, ClientError> {
        self.project(id).await
    }

    pub async fn project(&self, id: ProjectId) -> Result<Project, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/projects/{id}", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn session_context(
        &self,
        root: CommandId,
        before: Option<u64>,
    ) -> Result<desktop_reads::SessionContext, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/desktop/sessions/{root}/context", self.base))
                .query(
                    &before
                        .map(|before| [("before", before)])
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>(),
                )
                .send()
                .await,
        )
        .await
    }

    pub async fn task_payload(&self, id: TicketId) -> Result<Ticket, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/tasks/{id}", self.base))
                .timeout(Duration::from_secs(60))
                .send()
                .await,
        )
        .await
    }

    pub async fn archive_window(
        &self,
        id: CommandId,
        after: Option<u64>,
        before: Option<u64>,
    ) -> Result<ArchiveWindow, ClientError> {
        self.archive_view(id, after, before, false).await
    }

    pub async fn conversation_window(
        &self,
        id: CommandId,
        after: Option<u64>,
        before: Option<u64>,
    ) -> Result<ArchiveWindow, ClientError> {
        self.archive_view(id, after, before, true).await
    }

    /// Same-origin structured administration; never follow a user-provided URL.
    pub async fn management_request(
        &self,
        method: &str,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<serde_json::Value, ClientError> {
        self.management_request_detailed(method, path, body)
            .await
            .map_err(|e| e.error)
    }

    pub async fn management_request_detailed(
        &self,
        method: &str,
        path: &str,
        body: &serde_json::Value,
    ) -> Result<serde_json::Value, RequestFailure> {
        if !path.starts_with("/v1/") || path.contains("..") || path.contains(['#', '\\']) {
            return Err(ClientError::InvalidResponse.into());
        }
        let request = match method {
            "GET" => self.http.get(format!("{}{path}", self.base)),
            "POST" => self.http.post(format!("{}{path}", self.base)).json(body),
            "PUT" => self.http.put(format!("{}{path}", self.base)).json(body),
            "PATCH" => self.http.patch(format!("{}{path}", self.base)).json(body),
            "DELETE" => self.http.delete(format!("{}{path}", self.base)).json(body),
            _ => return Err(ClientError::InvalidResponse.into()),
        };
        let request = if let Some(timeout) = management_timeout(method, path) {
            request.timeout(timeout)
        } else {
            request
        };
        let response = request
            .send()
            .await
            .map_err(|error| RequestFailure::from(ClientError::request(error)))?;
        let status = response.status();
        if !status.is_success() {
            let api = response.json::<ApiError>().await.ok();
            return Err(RequestFailure {
                error: ClientError::Http {
                    status,
                    code: api.as_ref().map(|e| e.code.clone()),
                    current_revision: api.as_ref().and_then(|e| e.current_revision),
                    detail: api.as_ref().map(|e| e.message.clone()),
                },
                message: api.map(|e| e.message),
            });
        }
        response.json().await.map_err(|error| {
            if error.is_timeout() {
                ClientError::RequestTimeout.into()
            } else {
                ClientError::InvalidResponse.into()
            }
        })
    }

    pub async fn instances(&self) -> Result<Vec<OpenCodeInstance>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/instances", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn report_instances(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        body: &ReportInstances,
    ) -> Result<(), ClientError> {
        Self::decode(
            self.http
                .put(format!("{}/v1/runners/{runner}/instances", self.base))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn notifications(
        &self,
        before: Option<u64>,
    ) -> Result<NotificationPage, ClientError> {
        let mut request = self.http.get(format!("{}/v1/notifications", self.base));
        if let Some(before) = before {
            request = request.query(&[("before", before)]);
        }
        Self::decode(request.send().await).await
    }

    pub async fn unread_notifications(
        &self,
        before: Option<u64>,
    ) -> Result<NotificationPage, ClientError> {
        let mut request = self
            .http
            .get(format!("{}/v1/notifications/unread", self.base));
        if let Some(before) = before {
            request = request.query(&[("before", before)]);
        }
        Self::decode(request.send().await).await
    }

    pub async fn submit_task(&self, body: &SubmitTask) -> Result<Ticket, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/tasks/submit", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn retry_task(&self, id: TicketId, body: &RetryTask) -> Result<Ticket, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/tasks/{id}/retry", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn archive_files(
        &self,
        id: CommandId,
        through: Option<u64>,
    ) -> Result<ArchiveBlobIndex, ClientError> {
        let mut request = self
            .http
            .get(format!("{}/v1/commands/{id}/files", self.base));
        if let Some(revision) = through {
            request = request.query(&[("through_revision", revision)]);
        }
        Self::decode(request.send().await).await
    }

    pub async fn archive_file_chunk(
        &self,
        id: CommandId,
        hash: &str,
        offset: u64,
    ) -> Result<ArchiveBlobChunk, ClientError> {
        if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(ClientError::InvalidResponse);
        }
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/commands/{id}/files/{hash}/{offset}",
                    self.base
                ))
                .send()
                .await,
        )
        .await
    }

    pub async fn subagent_asset_chunk(
        &self,
        root: CommandId,
        hash: &str,
        offset: u64,
    ) -> Result<ArchiveBlobChunk, ClientError> {
        if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(ClientError::InvalidResponse);
        }
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/commands/{root}/subagent-assets/{hash}/{offset}",
                    self.base
                ))
                .send()
                .await,
        )
        .await
    }

    pub async fn report_archive_file(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ReportArchiveBlob,
    ) -> Result<ArchiveBlobProgress, ClientError> {
        Self::decode(
            self.http
                .put(format!(
                    "{}/v1/runners/{runner}/commands/{id}/files",
                    self.base
                ))
                .header("x-factory-runner-registration", registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn archive_inventory(
        &self,
        command: &RunnerCommand,
        registration: RegistrationId,
    ) -> Result<factory_core::conversation_order::BodyInventory, ClientError> {
        use factory_core::conversation_order::BODY_HEADER;
        let response = self
            .http
            .get(format!(
                "{}/v1/runners/{}/commands/{}/archive",
                self.base, command.runner_id, command.id
            ))
            .header("x-factory-runner-registration", registration.to_string())
            .header(BODY_HEADER, "1")
            .query(&[("ownership_epoch", command.ownership_epoch)])
            .send()
            .await;
        if response
            .as_ref()
            .is_ok_and(|r| r.status().is_success() && !r.headers().contains_key(BODY_HEADER))
        {
            return Ok(Default::default());
        }
        Self::decode(response).await
    }

    pub async fn runner_archive(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
        after: u64,
        through: u64,
    ) -> Result<ArchivePage, ClientError> {
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/runners/{runner}/commands/{id}/archive",
                    self.base
                ))
                .header("x-factory-runner-registration", registration.to_string())
                .query(&[
                    ("ownership_epoch", epoch),
                    ("after", after),
                    ("through_revision", through),
                    ("supplement_only", 1),
                ])
                .send()
                .await,
        )
        .await
    }
}
