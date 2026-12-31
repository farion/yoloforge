//! Workspace execution, cleanup, checkpoint and runtime-termination requests.
use super::*;

impl FactoryClient {
    pub async fn report_hosted_review(
        &self,
        id: CommandId,
        body: &ReportHostedReview,
    ) -> Result<HostedReview, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/commands/{id}/hosting", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn set_session_limit(
        &self,
        id: ProjectId,
        b: &SetSessionLimit,
    ) -> Result<Project, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/projects/{id}/session-limit", self.base))
                .json(b)
                .send()
                .await,
        )
        .await
    }

    pub async fn pause_project(
        &self,
        id: ProjectId,
        b: &PauseProject,
    ) -> Result<Project, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/projects/{id}/pause", self.base))
                .json(b)
                .send()
                .await,
        )
        .await
    }

    pub async fn setup_project(&self, b: &SetupProject) -> Result<ProjectSetupResult, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/projects/setup", self.base))
                .json(b)
                .send()
                .await,
        )
        .await
    }

    pub async fn scheduler_policy(
        &self,
        id: ProjectId,
    ) -> Result<Option<SchedulerPolicy>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/projects/{id}/scheduler", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn set_scheduler(
        &self,
        id: ProjectId,
        body: &SetScheduler,
    ) -> Result<SchedulerPolicy, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/projects/{id}/scheduler", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn set_dependencies(
        &self,
        id: TicketId,
        body: &SetDependencies,
    ) -> Result<Ticket, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/tickets/{id}/dependencies", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn request_review(
        &self,
        id: StreamId,
        body: &RequestReview,
    ) -> Result<RunnerCommand, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/streams/{id}/review", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn request_integration(
        &self,
        id: StreamId,
        body: &RequestIntegration,
    ) -> Result<RunnerCommand, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/streams/{id}/integrate", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn review_job(&self, id: CommandId) -> Result<ReviewJob, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/commands/{id}/review", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn runner_review_job(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
    ) -> Result<ReviewJob, ClientError> {
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/runners/{runner}/commands/{id}/review",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .query(&[("epoch", epoch)])
                .send()
                .await,
        )
        .await
    }

    pub async fn input_cleanup_allowed(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        command: CommandId,
        epoch: u64,
    ) -> Result<bool, ClientError> {
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/runners/{runner}/commands/{command}/input-cleanup",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .query(&[("epoch", epoch)])
                .send()
                .await,
        )
        .await
    }

    pub async fn pending_input_purges(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
    ) -> Result<Vec<input_purges::InputPurgeJob>, ClientError> {
        self.queue(format!("/v1/runners/{runner}/input-purges"), registration)
            .await
    }

    pub async fn agent_session_deletion(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
    ) -> Result<Option<project_agents::SessionDeletion>, ClientError> {
        self.queue(
            format!("/v1/runners/{runner}/agent-session-deletions"),
            registration,
        )
        .await
    }

    pub async fn report_agent_session_deletion(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        root: CommandId,
        report: &project_agents::DeletionReport,
    ) -> Result<(), ClientError> {
        Self::decode(
            self.http
                .put(format!(
                    "{}/v1/runners/{runner}/agent-session-deletions/{root}",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(report)
                .send()
                .await,
        )
        .await
    }

    pub async fn input_purge_status(
        &self,
        ticket: TicketId,
    ) -> Result<input_purges::InputPurgeStatus, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/tasks/{ticket}/input-purge", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn report_input_purge(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        request: RequestId,
        body: &input_purges::InputPurgeReport,
    ) -> Result<input_purges::InputPurgeStatus, ClientError> {
        Self::decode(
            self.http
                .put(format!(
                    "{}/v1/runners/{runner}/input-purges/{request}",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn terminal_cleanup_commands(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
    ) -> Result<Vec<RunnerCommand>, ClientError> {
        self.queue(
            format!("/v1/runners/{runner}/runtime-cleanups"),
            registration,
        )
        .await
    }

    pub async fn worktree_cleanup_allowed(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        candidate: &crate::worktree_cleanup::Candidate,
    ) -> Result<bool, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/worktree-cleanups/check",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(candidate)
                .send()
                .await,
        )
        .await
    }

    pub async fn worktree_cleanups_allowed(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        candidates: &[crate::worktree_cleanup::Candidate],
    ) -> Result<Vec<bool>, ClientError> {
        if candidates.is_empty() {
            return Ok(Vec::new());
        }
        let response = self
            .http
            .post(format!(
                "{}/v1/runners/{runner}/worktree-cleanups/check",
                self.base
            ))
            .header(RUNNER_HEADER, registration.to_string())
            .json(candidates)
            .send()
            .await;
        Self::decode(response).await
    }

    pub async fn handoff(
        &self,
        id: StreamId,
        body: &HandoffStream,
    ) -> Result<Workstream, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/streams/{id}/handoff", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn upload_checkpoint_bundle(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
        bytes: Vec<u8>,
    ) -> anyhow::Result<BundleReceipt> {
        self.upload_snapshot_bundle(runner, registration, id, epoch, None, bytes)
            .await
    }

    pub async fn upload_snapshot_bundle(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
        snapshot: Option<&str>,
        bytes: Vec<u8>,
    ) -> anyhow::Result<BundleReceipt> {
        self.deliver_snapshot(runner, registration, id, epoch, snapshot, bytes)
            .await
    }

    pub async fn download_checkpoint_bundle(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
    ) -> anyhow::Result<Vec<u8>> {
        let response = self
            .http
            .get(format!(
                "{}/v1/runners/{runner}/commands/{id}/checkpoint-bundle",
                self.base
            ))
            .header(RUNNER_HEADER, registration.to_string())
            .query(&[("epoch", epoch)])
            .send()
            .await?
            .error_for_status()?;
        anyhow::ensure!(
            response
                .content_length()
                .is_some_and(|n| n <= CHECKPOINT_BUNDLE_LIMIT as u64),
            "Invalid checkpoint bundle length"
        );
        let bytes = response.bytes().await?;
        anyhow::ensure!(
            bytes.len() <= CHECKPOINT_BUNDLE_LIMIT,
            "Checkpoint bundle too large"
        );
        Ok(bytes.to_vec())
    }

    pub async fn checkpoint(&self, id: CommandId) -> Result<Option<CheckpointSpec>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/commands/{id}/checkpoint", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn runner_checkpoint(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
    ) -> Result<CheckpointSpec, ClientError> {
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/runners/{runner}/commands/{id}/checkpoint",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .query(&[("epoch", epoch)])
                .send()
                .await,
        )
        .await
    }

    pub async fn report_runtime_binding(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &RuntimeBinding,
    ) -> Result<RuntimeBinding, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/runtime-binding",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn termination(
        &self,
        id: CommandId,
    ) -> Result<Option<RuntimeTermination>, ClientError> {
        Self::decode(
            self.http
                .get(format!("{}/v1/commands/{id}/termination", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn request_termination(
        &self,
        id: CommandId,
        body: &RequestTermination,
    ) -> Result<RuntimeTermination, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/commands/{id}/termination", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn runner_termination(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
    ) -> Result<Option<RuntimeTermination>, ClientError> {
        if let Some(result) = self
            .reports
            .report(
                &self.base,
                runner,
                registration,
                id,
                ReportKind::Termination,
                &serde_json::json!({"epoch":epoch}),
            )
            .await
        {
            return result;
        }
        Self::decode(
            self.http
                .get(format!(
                    "{}/v1/runners/{runner}/commands/{id}/termination",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .query(&[("epoch", epoch)])
                .send()
                .await,
        )
        .await
    }

    pub async fn report_termination(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ReportTermination,
    ) -> Result<RuntimeTermination, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/termination",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }
}
