//! Runner discovery, project synchronization, release and MCP requests.
use super::*;

impl FactoryClient {
    pub async fn model_catalog_state(&self,runner:RunnerId,registration:RegistrationId,after:Option<RequestId>)
        ->Result<models::CatalogState,ClientError> {
        let mut request=self.http.get(format!("{}/v1/runners/{runner}/model-catalog/events",self.base))
            .header(RUNNER_HEADER,registration.to_string()).header(reqwest::header::ACCEPT,"text/event-stream")
            .query(&[("state",true)]).timeout(Duration::from_secs(3605));
        if let Some(after)=after {request=request.query(&[("after",after)]);}
        let response=request.send().await;
        if response.as_ref().is_ok_and(|response|response.status().is_success()
            && response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v|v.to_str().ok())
                .is_some_and(|v|v.split(';').next()==Some("text/event-stream"))) {
            return live::queue_value(response.map_err(|_|ClientError::Transport)?).await;
        }
        let value:serde_json::Value=Self::decode(response).await?;
        if let Ok(state)=serde_json::from_value(value.clone()) {return Ok(state);}
        // An older factory has no enabled-state contract. Do not probe a
        // native provider merely because its transport advertises support.
        let revision=serde_json::from_value(value).map_err(|_|ClientError::Transport)?;
        Ok(models::CatalogState {revision,claude_enabled:false})
    }
    pub async fn model_catalog_event(&self,runner:RunnerId,registration:RegistrationId,after:Option<RequestId>)
        ->Result<RequestId,ClientError> {
        let mut request=self.http.get(format!("{}/v1/runners/{runner}/model-catalog/events",self.base))
            .header(RUNNER_HEADER,registration.to_string()).timeout(Duration::from_secs(65));
        if let Some(after)=after {request=request.query(&[("after",after)]);}
        Self::decode(request.send().await).await
    }

    pub async fn poll_runner_diagnostics(&self, runner: RunnerId, registration: RegistrationId) -> Result<Option<runner_diagnostics::Job>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/diagnostics", self.base))
            .header(RUNNER_HEADER, registration.to_string()).timeout(Duration::from_secs(25)).send().await).await
    }

    pub async fn report_runner_diagnostics(&self, runner: RunnerId, registration: RegistrationId, id: RequestId, page: &runner_diagnostics::Page) -> Result<bool, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/diagnostics/{id}", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(page).send().await).await
    }

    pub async fn file_preview(&self, command: CommandId, request: &file_preview::Request) -> Result<file_preview::Preview, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/commands/{command}/file-preview", self.base))
            .timeout(Duration::from_secs(12)).json(request).send().await).await
    }

    pub async fn poll_file_preview(&self, runner: RunnerId, registration: RegistrationId) -> Result<Option<file_preview::Job>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/file-preview", self.base))
            .header(RUNNER_HEADER, registration.to_string()).timeout(Duration::from_secs(25)).send().await).await
    }

    pub async fn report_file_preview(&self, runner: RunnerId, registration: RegistrationId, id: RequestId, preview: &file_preview::Preview) -> Result<bool, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/file-preview/{id}", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(preview).send().await).await
    }

    pub async fn pending_direct_discard(&self, runner: RunnerId, registration: RegistrationId) -> Result<Option<crate::directs::DirectWorktreeDiscard>, ClientError> {
        self.queue(format!("/v1/runners/{runner}/direct-discard"),registration,Option::is_some).await
    }

    pub async fn report_direct_discard(&self, runner: RunnerId, registration: RegistrationId, request: RequestId, complete: bool) -> Result<bool, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/direct-discard/{request}",self.base))
            .header(RUNNER_HEADER,registration.to_string()).json(&complete).send().await).await
    }

    pub async fn desktop_presence(&self) -> Result<DesktopPresence, ClientError> {
        let started = std::time::Instant::now();
        let result = Self::decode(self.with_ping(
            self.http.get(format!("{}/v1/desktop/presence", self.base)))
            .send().await).await;
        if result.is_ok() { self.record_ping(started); }
        result
    }

    pub async fn runner_work_status(&self, runner: RunnerId) -> Result<RunnerWorkStatus, ClientError> {
        let status:RunnerWorkStatus=Self::decode(self.http.get(format!("{}/v1/desktop/runners/{runner}/work-status",self.base))
            .send().await).await?;
        if status.runner_id!=runner { return Err(ClientError::InvalidResponse); }
        Ok(status)
    }

    pub async fn sync_projects(&self, runner: RunnerId, reg: RegistrationId) -> Result<Vec<project_sync::Project>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/project-sync", self.base))
            .header(RUNNER_HEADER, reg.to_string()).send().await).await
    }

    /// Transport keepalives return the same cursor. They never represent work.
    pub async fn sync_event(&self, after: Option<RequestId>,
        runner: Option<(RunnerId, RegistrationId)>) -> Result<RequestId, ClientError> {
        let path = runner.map_or_else(||"/v1/sync-events".to_owned(),
            |(id, _)|format!("/v1/runners/{id}/sync-events"));
        let mut request = self.http.get(format!("{}{path}",self.base)).timeout(Duration::from_secs(25));
        if let Some(after) = after { request = request.query(&[("after",after.to_string())]); }
        if let Some((_, registration)) = runner { request = request.header(RUNNER_HEADER, registration.to_string()); }
        Self::decode(request.send().await).await
    }

    pub async fn wait_sync_event(&self, after: RequestId,
        runner: Option<(RunnerId, RegistrationId)>) -> Result<RequestId, ClientError> {
        changed_sync_cursor(after, ||self.sync_event(Some(after),runner)).await
    }

    pub async fn main_delivery(&self, runner: RunnerId, reg: RegistrationId) -> Result<Option<project_sync::MainDelivery>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/main-delivery",self.base))
            .header(RUNNER_HEADER,reg.to_string()).send().await).await
    }

    pub async fn main_delivery_receipt(&self,runner: RunnerId,reg: RegistrationId,request: RequestId,
        receipt: &project_sync::MainDeliveryReceipt) -> Result<(),ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/main-delivery/{request}",self.base))
            .header(RUNNER_HEADER,reg.to_string()).json(receipt).send().await).await
    }

    pub async fn checkout_verification(&self, runner: RunnerId, reg: RegistrationId) -> Result<Option<project_sync::CheckoutVerification>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/checkout-verification", self.base))
            .header(RUNNER_HEADER, reg.to_string()).send().await).await
    }

    pub async fn report_sync_storage(&self, runner: RunnerId, reg: RegistrationId, storage: &project_sync::RunnerStorage) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/sync-storage", self.base))
            .header(RUNNER_HEADER, reg.to_string()).json(storage).send().await).await
    }

    pub async fn finish_checkout_verification(&self, runner: RunnerId, reg: RegistrationId, result: &project_sync::CheckoutVerificationResult) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/checkout-verification", self.base))
            .header(RUNNER_HEADER, reg.to_string()).json(result).send().await).await
    }

    pub async fn sync_offer(&self, runner: RunnerId, id: ProjectId, input: &project_sync::Input) -> Result<project_sync::State> {
        let request = self.http.put(format!("{}/v1/runners/{runner}/project-sync/{id}", self.base))
            .header(RUNNER_HEADER, input.registration.to_string()).query(input);
        Ok(Self::decode(request.body("").send().await).await?)
    }

    pub async fn sync_ack(&self, runner: RunnerId, id: ProjectId, input: &project_sync::Input) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/project-sync/{id}", self.base))
            .header(RUNNER_HEADER, input.registration.to_string()).json(input).send().await).await
    }

    pub async fn complete_sync_repair(&self, runner: RunnerId, reg: RegistrationId, id: ProjectId,
        input: &project_sync::RepairReceipt,
    ) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/sync/{id}/repair", self.base))
            .header(RUNNER_HEADER, reg.to_string()).json(input).send().await).await
    }

    pub async fn request_sync_repair(&self, id: ProjectId, input: &project_sync::Repair) -> Result<project_sync::State, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/projects/{id}/sync-repair", self.base))
            .json(input).send().await).await
    }

    pub async fn sync_activity(&self, runner: RunnerId, reg: RegistrationId, id: ProjectId, input: &project_sync::Activity) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/project-sync/{id}/activity", self.base))
            .header(RUNNER_HEADER, reg.to_string()).timeout(Duration::from_secs(1))
            .json(input).send().await).await
    }

    pub async fn release_checkouts(&self, runner: RunnerId, registration: RegistrationId) -> Result<Vec<releases::Checkout>, ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/releases/checkouts", self.base))
            .header(RUNNER_HEADER, registration.to_string()).timeout(Duration::from_secs(4)).send().await).await
    }

    pub async fn next_project_check(&self, runner: RunnerId, registration: RegistrationId) -> Result<Option<crate::project_checks::Job>,ClientError> {
        self.queue_post(format!("/v1/runners/{runner}/validations/next"),registration,Option::is_some).await
    }

    pub async fn project_check_runs(&self,project:ProjectId) -> Result<Vec<crate::project_checks::Run>,ClientError> {
        Self::decode(self.http.get(format!("{}/v1/projects/{project}/validations",self.base)).send().await).await
    }

    pub async fn runner_project_check_runs(&self,runner:RunnerId,registration:RegistrationId,command:CommandId)
        -> Result<Vec<crate::project_checks::Run>,ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/commands/{command}/validations",self.base))
            .header(RUNNER_HEADER,registration.to_string()).send().await).await
    }

    pub async fn update_project_check(&self, runner: RunnerId, registration: RegistrationId,id: RequestId,
        input: &crate::project_checks::Update) -> Result<bool,ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/validations/{id}",self.base))
            .header(RUNNER_HEADER,registration.to_string()).timeout(Duration::from_secs(5)).json(input).send().await).await
    }

    pub async fn engineer_publication(&self, runner: RunnerId, registration: RegistrationId,project: ProjectId) -> Result<Option<CommandId>,ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/project-engineer/{project}",self.base))
            .header(RUNNER_HEADER,registration.to_string()).send().await).await
    }

    pub async fn publish_engineer(&self,runner:RunnerId,registration:RegistrationId,project:ProjectId,
        input:&crate::project_checks::Publish,bundle:&std::path::Path) -> Result<(),ClientError> {
        let file=tokio::fs::File::open(bundle).await.map_err(|_|ClientError::InvalidResponse)?;
        let len=file.metadata().await.map_err(|_|ClientError::InvalidResponse)?.len();
        Self::decode(self.bundles.put(format!("{}/v1/runners/{runner}/project-engineer/{project}",self.base))
            .header(RUNNER_HEADER,registration.to_string()).query(input)
            .header(header::CONTENT_LENGTH,len).body(file).send().await).await
    }

    pub async fn engineer_publication_for_checkout(&self, runner: RunnerId, registration: RegistrationId,
        checkout:&releases::Checkout) -> Result<Option<CommandId>,ClientError> {
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/project-engineer/{}",self.base,checkout.project))
            .header(RUNNER_HEADER,registration.to_string())
            .query(&crate::project_checks::PublicationSource {path:Some(checkout.path.clone()),branch:Some(checkout.branch.clone())})
            .send().await).await
    }

    pub async fn engineer_publication_error(&self,runner:RunnerId,registration:RegistrationId,project:ProjectId,
        input:&crate::project_checks::PublicationError) -> Result<(),ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/project-engineer/{project}",self.base))
            .header(RUNNER_HEADER,registration.to_string()).json(input).send().await).await
    }

    pub async fn listen_for_release(&self, runner: RunnerId, registration: RegistrationId, observations: &[releases::Observation]) -> Result<Option<releases::Job>, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/releases/listen", self.base))
            .query(&[("wait_seconds",releases::LISTEN_SECONDS)])
            .header(RUNNER_HEADER, registration.to_string()).timeout(Duration::from_secs(releases::LISTEN_SECONDS+5)).json(observations).send().await).await
    }

    pub async fn update_release(&self, runner: RunnerId, registration: RegistrationId, id: RequestId, update: &releases::Update) -> Result<releases::Directive, ClientError> {
        // Progress reports share the runner's 30-second bounded retry window.
        // Allow a busy build host time to respond without losing the lease.
        let timeout = if update.finish == Some(releases::Status::Succeeded) { 25 } else { 8 };
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/releases/{id}", self.base))
            .header(RUNNER_HEADER, registration.to_string()).timeout(Duration::from_secs(timeout)).json(update).send().await).await
    }

    /// Bidirectional, event-driven tag sync, including tag-only changes at an
    /// unchanged main. Never fetch an external remote or modify working files.
    pub async fn sync_git_tags(&self, project: ProjectId,
        runner: Option<(RunnerId, RegistrationId)>, repo: &std::path::Path,
        git: factory_platform::git_tags::Git) -> Result<project_sync::TagSync> {
        use factory_platform::git_tags as tags;
        let endpoint=match runner {
            Some((runner,_))=>format!("{}/v1/runners/{runner}/sync/{project}/git-tags",self.base),
            None=>format!("{}/v1/projects/{project}/git-tags",self.base),
        };
        let request=|method| {
            let request=self.bundles.request(method,&endpoint);
            match runner {Some((_,reg))=>request.header(RUNNER_HEADER,reg.to_string()),None=>request}
        };
        let mut remote:project_sync::TagState=match Self::decode(request(reqwest::Method::GET).send().await).await {
            Ok(state)=>state,
            Err(ClientError::Http {status:StatusCode::NOT_FOUND,code:None|Some(ErrorCode::NotFound),..})=>
                return Ok(project_sync::TagSync::Unsupported),
            Err(error)=>return Err(error.into()),
        };
        let path=repo.to_path_buf();
        let local=tokio::task::spawn_blocking(move ||tags::list(&path,git)).await??;
        let outgoing=tags::additions(&local,&remote.tags)?;
        // Check both directions before writing any tags.
        tags::additions(&remote.tags,&local)?;
        if !outgoing.is_empty() {
            let missing:tags::Tags=Self::decode(request(reqwest::Method::PATCH).json(&outgoing).send().await).await?;
            if !missing.is_empty() {
                self.push_git_objects(project,runner,repo,&missing.values().cloned().collect::<Vec<_>>()).await?;
                let still_missing:tags::Tags=Self::decode(request(reqwest::Method::PATCH).json(&outgoing).send().await).await?;
                ensure!(still_missing.is_empty(),"Factory tag objects missing after native Git push");
            }
            remote=Self::decode(request(reqwest::Method::GET).send().await).await?;
        }
        let incoming=tags::additions(&remote.tags,&local)?;
        let path=repo.to_path_buf();
        let known=tokio::task::spawn_blocking(move || -> Result<tags::Tags> {
            let known=tags::available(&path,&incoming,git);
            tags::publish(&path,&known,git)?;
            Ok(known)
        }).await??;
        let incoming=tags::additions(&remote.tags,&local)?;
        let incoming=tags::additions(&incoming,&known)?;
        self.fetch_git_tags(project,runner,repo,&incoming).await?;
        Ok(project_sync::TagSync::Complete)
    }

    /// One-way release-result transport. A retained release checkout must never
    /// import newer project tags or return unrelated inherited/partial tags.
    pub async fn return_git_tags(&self,project:ProjectId,runner:RunnerId,registration:RegistrationId,
        repo:&std::path::Path,selected:factory_platform::git_tags::Tags,
        _git:factory_platform::git_tags::Git)->Result<project_sync::TagSync> {
        use factory_platform::git_tags as tags;
        if selected.is_empty() {return Ok(project_sync::TagSync::Complete);}
        let endpoint=format!("{}/v1/runners/{runner}/sync/{project}/git-tags",self.base);
        let request=|method|self.bundles.request(method,&endpoint).header(RUNNER_HEADER,registration.to_string());
        let remote:project_sync::TagState=match Self::decode(request(reqwest::Method::GET).send().await).await {
            Ok(state)=>state,
            Err(ClientError::Http {status:StatusCode::NOT_FOUND,code:None|Some(ErrorCode::NotFound),..})=>
                return Ok(project_sync::TagSync::Unsupported),
            Err(error)=>return Err(error.into()),
        };
        let outgoing=tags::additions(&selected,&remote.tags)?;
        if !outgoing.is_empty() {
            let missing:tags::Tags=Self::decode(request(reqwest::Method::PATCH).json(&outgoing).send().await).await?;
            ensure!(missing.iter().all(|(name,oid)|outgoing.get(name)==Some(oid)),
                "Factory requested tags outside the release result");
            if !missing.is_empty() {
                self.push_git_objects(project,Some((runner,registration)),repo,&missing.values().cloned().collect::<Vec<_>>()).await?;
                let still_missing:tags::Tags=Self::decode(request(reqwest::Method::PATCH).json(&outgoing).send().await).await?;
                ensure!(still_missing.is_empty(),"Factory release tag objects missing after native Git push");
                let receipt:project_sync::TagState=Self::decode(request(reqwest::Method::GET).send().await).await?;
                ensure!(selected.iter().all(|(name,oid)|receipt.tags.get(name)==Some(oid)),
                    "Factory release tag receipt missing");
            }
        }
        Ok(project_sync::TagSync::Complete)
    }

    pub async fn pending_release_returns(&self, runner: RunnerId, registration: RegistrationId)
        -> Result<Vec<releases::ReturnJob>, ClientError> {
        self.queue(format!("/v1/runners/{runner}/releases/returns"),registration,
            |jobs:&Vec<releases::ReturnJob>|!jobs.is_empty()).await
    }

    pub async fn return_release(&self, runner: RunnerId, registration: RegistrationId, release: RequestId,
        input: &releases::ReturnCommit) -> Result<releases::ReturnReceipt, ClientError> {
        let request=self.http.put(format!("{}/v1/runners/{runner}/releases/{release}/return",self.base))
            .header(RUNNER_HEADER,registration.to_string()).query(input);
        Self::decode(request.body("").send().await).await
    }

    pub async fn release_return_failure(&self, runner: RunnerId, registration: RegistrationId, release: RequestId,
        input: &releases::ReturnFailure) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/releases/{release}/return",self.base))
            .header(RUNNER_HEADER,registration.to_string()).json(input).send().await).await
    }

    pub async fn factory_skill_bundle(
        &self, runner: RunnerId, registration: RegistrationId, command: CommandId, skill: &FactorySkillRef,
    ) -> Result<skills::FactorySkillBundle, ClientError> {
        if !skill.is_valid() { return Err(ClientError::InvalidResponse); }
        let bundle: skills::FactorySkillBundle = Self::decode(self.http.get(format!(
            "{}/v1/runners/{runner}/commands/{command}/skills/{}/{}",self.base,skill.id,skill.version))
            .header(RUNNER_HEADER,registration.to_string()).send().await).await?;
        if bundle.reference != *skill || !skills::valid_skill_files(&bundle.files) {
            return Err(ClientError::InvalidResponse);
        }
        Ok(bundle)
    }

    pub async fn project_knowledge_grant(&self, runner: RunnerId, registration: RegistrationId,
        command: CommandId) -> Result<Option<project_knowledge::Grant>, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/commands/{command}/project-knowledge-grant",self.base))
            .header(RUNNER_HEADER,registration.to_string()).send().await).await
    }

    pub async fn values_grant(&self, runner: RunnerId, registration: RegistrationId, command: CommandId)
        -> Result<Option<settings_values::RunGrant>, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/commands/{command}/values-grant",self.base))
            .header(RUNNER_HEADER,registration.to_string()).send().await).await
    }

    pub async fn take_local_mcp_probe(
        &self, runner: RunnerId, registration: RegistrationId,
    ) -> Result<Option<mcp::LocalMcpProbe>, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/mcp-tests/take", self.base))
            .header(RUNNER_HEADER, registration.to_string()).send().await).await
    }

    pub async fn finish_local_mcp_probe(
        &self, runner: RunnerId, registration: RegistrationId, result: &mcp::LocalMcpProbeView,
    ) -> Result<mcp::LocalMcpProbeView, ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/mcp-tests", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(result).send().await).await
    }

    pub async fn remote_mcp_lease(
        &self, runner: RunnerId, registration: RegistrationId, command: CommandId, id: &str,
    ) -> Result<(String, String), ClientError> {
        if !valid_repo_skill_id(id) {
            return Err(ClientError::InvalidResponse);
        }
        let lease: mcp::RemoteMcpLease = Self::decode(
            self.http.get(format!("{}/v1/runners/{runner}/commands/{command}/mcp/{id}", self.base))
                .header(RUNNER_HEADER, registration.to_string()).send().await,
        ).await?;
        if lease.path != format!("/mcp-runtime/{runner}/{command}/{id}")
            || lease.token.len() != 64 || !lease.token.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(ClientError::InvalidResponse);
        }
        Ok((format!("{}{}", self.base, lease.path), lease.token))
    }
}
