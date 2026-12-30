//! Session control, questions, knowledge and incremental observations.
use super::*;

#[cfg(test)]
#[path = "../../tests/unit/client/session_reports.rs"]
mod tests;

pub(super) fn compressed(json:&[u8])->Result<Option<Vec<u8>>,ClientError> {
    use std::io::Write;
    if json.len()<8192 {return Ok(None);}
    let mut encoder=flate2::write::GzEncoder::new(Vec::new(),flate2::Compression::fast());
    let bytes=encoder.write_all(json).and_then(|_|encoder.finish())
        .map_err(|e|ClientError::Transport(e.to_string()))?;
    Ok((bytes.len()<json.len()).then_some(bytes))
}

impl FactoryClient {
    fn session_report(&self,request:reqwest::RequestBuilder,body:&impl serde::Serialize)
        ->Result<reqwest::RequestBuilder,ClientError> {
        if !self.gzip_reports.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(request.json(body));
        }
        let json=serde_json::to_vec(body).map_err(|e|ClientError::Transport(e.to_string()))?;
        let request=request.header(header::CONTENT_TYPE,"application/json");
        if let Some(bytes)=compressed(&json)? {
            return Ok(request.header(header::CONTENT_ENCODING,"gzip").body(bytes));
        }
        Ok(request.body(json))
    }

    pub async fn knowledge_note(&self, id: KnowledgeId) -> Result<KnowledgeNote, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/knowledge/{id}", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn supervisor_policy(
        &self,
        id: ProjectId,
    ) -> Result<Option<SupervisorPolicy>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/projects/{id}/supervisor", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn set_supervisor(
        &self,
        id: ProjectId,
        body: &SetSupervisor,
    ) -> Result<SupervisorPolicy, ClientError> {
        Self::decode(
            self.http
                .put(format!("{}/v1/projects/{id}/supervisor", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn supervisor_evaluations(
        &self,
        id: ProjectId,
    ) -> Result<Vec<SupervisorEvaluation>, ClientError> {
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/projects/{id}/supervisor/evaluations",
                    self.base
                ))
                .send()
                .await,
        )
        .await
    }

    pub async fn close_session(
        &self,
        id: CommandId,
        body: &CloseSession,
    ) -> Result<SessionClosure, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/commands/{id}/closure", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn session_closure(
        &self,
        id: CommandId,
    ) -> Result<Option<SessionClosure>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/commands/{id}/closure", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn continue_agent(
        &self,
        id: StreamId,
        body: &ContinueAgent,
    ) -> Result<RunnerCommand, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/streams/{id}/continue", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn request_compaction(
        &self,
        id: CommandId,
        body: &RequestCompaction,
    ) -> Result<Compaction, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/commands/{id}/compaction", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn compaction(&self, id: CommandId) -> Result<Option<Compaction>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/commands/{id}/compaction", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn runner_compaction(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
    ) -> Result<Option<Compaction>, ClientError> {
        if let Some(result)=self.reports.report(&self.base,runner,registration,id,ReportKind::Compaction,&serde_json::json!({"epoch":epoch})).await {
            return result;
        }
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/runners/{runner}/commands/{id}/compaction",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .query(&[("epoch", epoch)])
                .send()
                .await,
        )
        .await
    }

    pub async fn report_compaction(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ReportCompaction,
    ) -> Result<Compaction, ClientError> {
        Self::decode(
            self.http
                .put(format!(
                    "{}/v1/runners/{runner}/commands/{id}/compaction",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn archive(
        &self,
        id: CommandId,
        after: u64,
        through: Option<u64>,
    ) -> Result<ArchivePage, ClientError> {
        let mut request = self
            .http
            .get(format!("{}/v1/commands/{id}/archive", self.base))
            .query(&[("after", after)]);
        if let Some(revision) = through {
            request = request.query(&[("through_revision", revision)]);
        }
        Self::decode(request.send().await).await
    }

    pub async fn report_archive(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ReportArchive,
    ) -> Result<ArchiveStatus, ClientError> {
        if let Some(result)=self.reports.report(&self.base,runner,registration,id,ReportKind::Archive,body).await {
            return result;
        }
        Self::decode(
            self.session_report(self.http.put(format!("{}/v1/runners/{runner}/commands/{id}/archive",self.base))
                .header(RUNNER_HEADER, registration.to_string()),body)?
                .send()
                .await,
        )
        .await
    }

    pub async fn report_subagent(&self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &crate::subagents::ReportSubagent) -> Result<bool, ClientError> {
        if let Some(result)=self.reports.report(&self.base,runner,registration,id,ReportKind::Subagent,body).await {
            return result;
        }
        Self::decode(self.http.put(format!("{}/v1/runners/{runner}/commands/{id}/subagents",self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }

    pub async fn report_navigation(&self,command:&RunnerCommand,registration:RegistrationId,
        body:&crate::subagents::NavigationReport)->Result<bool,ClientError> {
        let (runner,id)=(command.runner_id,command.id);
        for shell in std::iter::once(None).chain(body.shells.iter().map(Some)) {
            if shell.is_none() && body.sessions.is_empty() && !body.shells.is_empty(){continue;}
            let page=crate::subagents::NavigationReport {
                ownership_epoch:body.ownership_epoch,observed_unix_ms:body.observed_unix_ms,
                sessions:if shell.is_none(){body.sessions.clone()}else{vec![]},
                shells:shell.cloned().into_iter().collect(),
            };
            let received=match self.reports.report(&self.base,runner,registration,id,ReportKind::Navigation,&page).await {
                Some(result)=>result?,
                None=>Self::decode::<bool>(self.http.put(format!("{}/v1/runners/{runner}/commands/{id}/navigation",self.base))
                    .header(RUNNER_HEADER,registration.to_string()).json(&page).send().await).await?,
            };
            if !received {
                return Err(ClientError::InvalidResponse);
            }
        }
        Ok(true)
    }
    pub async fn navigation_inventory(&self,runner:RunnerId,registration:RegistrationId,
        body:&crate::subagents::NavigationInventory)
        ->Result<std::collections::BTreeMap<CommandId,crate::subagents::NavigationPresence>,ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/navigation",self.base))
            .header(RUNNER_HEADER,registration.to_string()).json(body).send().await).await
    }

    pub async fn navigation_cache(&self,command:&RunnerCommand,registration:RegistrationId)->Result<crate::subagents::SubagentPage,ClientError> {
        let (runner,id,epoch)=(command.runner_id,command.id,command.ownership_epoch);
        Self::decode(self.http.get(format!("{}/v1/runners/{runner}/commands/{id}/navigation?ownership_epoch={epoch}",self.base))
            .header(RUNNER_HEADER,registration.to_string()).send().await).await
    }

    pub async fn scan_subagent(&self, command: &RunnerCommand, registration: RegistrationId,
        body: &crate::subagents::SubagentScanPage) -> Result<Vec<crate::subagents::SubagentFileRef>, ClientError> {
        let (runner,id)=(command.runner_id,command.id);
        Self::decode(self.http.put(format!("{}/v1/runners/{runner}/commands/{id}/subagent-scan",self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }

    pub async fn report_native_statistics(&self, command:&RunnerCommand, registration:RegistrationId,
        body:&crate::statistics::ReportNativeStatistics)->Result<bool,ClientError> {
        let (runner,id)=(command.runner_id,command.id);
        let mut pending=body.pages().map_err(|_|ClientError::InvalidResponse)?;
        pending.reverse();
        while let Some(page)=pending.pop() {
            let result=match self.reports.report(&self.base,runner,registration,id,ReportKind::Statistics,&page).await {
                Some(result)=>result,
                None=>Self::decode::<bool>(self.http.put(format!("{}/v1/runners/{runner}/commands/{id}/statistics-source",self.base))
                    .header(RUNNER_HEADER,registration.to_string()).json(&page).send().await).await,
            };
            match result {
                Ok(true)=>{},
                Ok(false)=>return Ok(false),
                Err(error @ ClientError::Http {status:StatusCode::PAYLOAD_TOO_LARGE,..})=>{
                    if let Some((left,right))=page.split() {pending.push(right);pending.push(left);}
                    else {return Err(error);}
                },
                Err(error)=>return Err(error),
            }
        }
        Ok(true)
    }

    pub async fn native_statistics_paths(&self,command:&RunnerCommand,registration:RegistrationId,after:&str,through:u64)
        ->Result<crate::statistics::NativeStatisticsPaths,ClientError> {
        let (runner,id)=(command.runner_id,command.id);
        self.waiting_for_work(20).queue_request(self.http.get(format!("{}/v1/runners/{runner}/commands/{id}/statistics-source",self.base))
            .query(&[("ownership_epoch",command.ownership_epoch.to_string()),("after",after.to_owned()),("through",through.to_string())]),
            registration).await
    }

    pub async fn report_subagent_asset(&self, command: &RunnerCommand, registration: RegistrationId,
        body: &crate::subagents::SubagentAssetChunk) -> Result<ArchiveBlobProgress, ClientError> {
        let (runner,id)=(command.runner_id,command.id);
        Self::decode(self.http.put(format!("{}/v1/runners/{runner}/commands/{id}/subagent-assets",self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }

    pub async fn create_knowledge(
        &self,
        body: &CreateKnowledge,
    ) -> Result<KnowledgeNote, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/knowledge", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn retire_knowledge(
        &self,
        id: KnowledgeId,
        body: &RetireKnowledge,
    ) -> Result<KnowledgeNote, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/knowledge/{id}/retire", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn knowledge(&self, id: ProjectId) -> Result<Vec<KnowledgeNote>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/projects/{id}/knowledge", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn project_usage(&self, id: ProjectId) -> Result<ProjectUsage, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/projects/{id}/usage", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn token_budget(&self, id: ProjectId) -> Result<TokenBudget, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/projects/{id}/token-budget", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn set_token_budget(
        &self,
        id: ProjectId,
        body: &SetTokenBudget,
    ) -> Result<TokenBudget, ClientError> {
        Self::decode(
            self.http
                .put(format!("{}/v1/projects/{id}/token-budget", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn knowledge_context(
        &self,
        id: ProjectId,
        ticket: Option<TicketId>,
        budget: usize,
    ) -> Result<KnowledgeContext, ClientError> {
        self.knowledge_context_for_branch(id, ticket, None, budget)
            .await
    }

    pub async fn knowledge_context_for_branch(
        &self,
        id: ProjectId,
        ticket: Option<TicketId>,
        branch: Option<&str>,
        budget: usize,
    ) -> Result<KnowledgeContext, ClientError> {
        let mut request = self
            .http
            .get(format!("{}/v1/projects/{id}/context", self.base))
            .query(&[("budget_bytes", budget)]);
        if let Some(ticket) = ticket {
            request = request.query(&[("ticket", ticket)]);
        }
        if let Some(branch) = branch {
            request = request.query(&[("branch", branch)]);
        }
        Self::decode(request.send().await).await
    }

    pub async fn create_device(&self, body: &CreateDevice) -> Result<DeviceCredential, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/devices", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn devices(&self) -> Result<Vec<Device>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/devices", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn revoke_device(&self, id: DeviceId) -> Result<Device, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/devices/{id}/revoke", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn excerpt(&self, id: CommandId) -> Result<Option<SessionExcerpt>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/commands/{id}/excerpt", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn report_excerpt(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ReportExcerpt,
    ) -> Result<SessionExcerpt, ClientError> {
        if let Some(result)=self.reports.report(&self.base,runner,registration,id,ReportKind::Excerpt,body).await {
            return result;
        }
        Self::decode(
            self.session_report(self.http.put(format!("{}/v1/runners/{runner}/commands/{id}/excerpt",self.base))
                .header(RUNNER_HEADER, registration.to_string()),body)?
                .send()
                .await,
        )
        .await
    }

    pub async fn update_project(
        &self,
        id: ProjectId,
        body: &UpdateProject,
    ) -> Result<Project, ClientError> {
        Self::decode(
            self.http
                .patch(format!("{}/v1/projects/{id}", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn set_control(
        &self,
        id: StreamId,
        body: &SetControl,
    ) -> Result<StreamControl, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/streams/{id}/control", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn retry_control(
        &self,
        id: StreamId,
        body: &RetryControl,
    ) -> Result<StreamControl, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/streams/{id}/control/retry", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn poll_session_prompt_queue(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &SessionPromptQueuePoll,
    ) -> Result<Option<QueuedSessionPrompt>, ClientError> {
        if let Some(result)=self.reports.report(&self.base,runner,registration,id,ReportKind::PromptQueue,body).await {
            return result;
        }
        Self::decode(self.http.post(format!(
            "{}/v1/runners/{runner}/commands/{id}/prompt-queue", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }

    pub async fn poll_session_prompt_steering(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &SessionPromptSteeringPoll,
    ) -> Result<Option<RequestId>, ClientError> {
        Self::decode(self.http.post(format!(
            "{}/v1/runners/{runner}/commands/{id}/prompt-steering", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }

    pub async fn poll_prompt_delivery(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &PromptDeliveryPoll,
    ) -> Result<Vec<PromptDeliveryState>, ClientError> {
        Self::decode(self.http.post(format!(
            "{}/v1/runners/{runner}/commands/{id}/prompt-delivery", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }

    pub async fn settle_waiting_turn(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &SessionPromptQueuePoll,
    ) -> Result<bool, ClientError> {
        Self::decode(self.http.post(format!(
            "{}/v1/runners/{runner}/commands/{id}/waiting-turn", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }

    pub async fn pending_session_interrupts(&self, runner: RunnerId, registration: RegistrationId) -> Result<Vec<CommandId>, ClientError> {
        self.waiting_for_work(20).queue(format!("/v1/runners/{runner}/session-interrupts"),
            registration).await
    }

    pub async fn poll_session_interrupt(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &SessionInterruptPoll,
    ) -> Result<Option<RequestId>, ClientError> {
        if let Some(result)=self.reports.report(&self.base,runner,registration,id,ReportKind::Interrupt,body).await {
            return result;
        }
        Self::decode(self.http.post(format!(
            "{}/v1/runners/{runner}/commands/{id}/interrupt", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }

    pub async fn poll_session_selection(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &crate::directs::SessionSelectionPoll,
    ) -> Result<Option<crate::directs::SessionSelectionUpdate>, ClientError> {
        if let Some(result)=self.reports.report(&self.base,runner,registration,id,ReportKind::Selection,body).await {
            return result;
        }
        Self::decode(self.http.post(format!(
            "{}/v1/runners/{runner}/commands/{id}/selection", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }

    pub async fn runner_control(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
    ) -> Result<Option<StreamControl>, ClientError> {
        if let Some(result)=self.reports.report(&self.base,runner,registration,id,ReportKind::Control,&serde_json::json!({"epoch":epoch})).await {
            return result;
        }
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/runners/{runner}/commands/{id}/control",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .query(&[("epoch", epoch)])
                .send()
                .await,
        )
        .await
    }

    pub async fn report_control(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ReportControl,
    ) -> Result<StreamControl, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/control",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn answer_question(
        &self,
        id: QuestionId,
        body: &AnswerQuestion,
    ) -> Result<Question, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/questions/{id}/answer", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn sync_questions(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &QuestionSnapshot,
    ) -> Result<Vec<RunnerQuestion>, ClientError> {
        if let Some(result)=self.reports.report(&self.base,runner,registration,id,ReportKind::Questions,body).await {
            return result;
        }
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/questions",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn answer_delivery(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: QuestionId,
        body: &AnswerDelivery,
    ) -> Result<Question, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/questions/{id}/delivery",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn update_profile(
        &self,
        id: ProjectId,
        body: &UpdateProfile,
    ) -> Result<Project, ClientError> {
        Self::decode(
            self.http
                .patch(format!("{}/v1/projects/{id}/profile", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn observe_agent(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ObserveAgent,
    ) -> Result<RunnerCommand, ClientError> {
        if let Some(result)=self.reports.report(&self.base,runner,registration,id,ReportKind::Observe,body).await {
            return result;
        }
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/observe",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn observe_agent_report(&self,runner:RunnerId,registration:RegistrationId,id:CommandId,
        body:&ObserveAgentReport) -> Result<RunnerCommand,ClientError> {
        if let Some(result)=self.reports.report(&self.base,runner,registration,id,ReportKind::Observe,body).await {
            return result;
        }
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/commands/{id}/observe",self.base))
            .header(RUNNER_HEADER,registration.to_string()).json(body).send().await).await
    }
}
