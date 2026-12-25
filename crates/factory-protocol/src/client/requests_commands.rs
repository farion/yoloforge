//! Command inbox, result delivery and publication recovery.
use super::*;

impl FactoryClient {
    pub async fn create_stream(&self, body: &CreateStream) -> Result<Workstream, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/streams", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn enqueue(
        &self,
        id: StreamId,
        body: &EnqueueCommand,
    ) -> Result<RunnerCommand, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/streams/{id}/commands", self.base))
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn pending(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
    ) -> Result<Vec<RunnerCommand>, ClientError> {
        self.pending_wait(runner, registration, 0).await
    }

    pub async fn pending_wait(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        seconds: u8,
    ) -> Result<Vec<RunnerCommand>, ClientError> {
        self.pending_channel(runner, registration, seconds, &[]).await
    }

    /// Keep a receive request open even when there are known active commands.
    /// The deadline reconciles transport/assignment state; callers with native
    /// events do not treat an unchanged response as another execution pass.
    pub async fn pending_channel(
        &self, runner: RunnerId, registration: RegistrationId, seconds: u8,
        known: &[CommandId],
    ) -> Result<Vec<RunnerCommand>, ClientError> {
        self.pending_channel_update(runner,registration,seconds,known).await.map(|(commands,_)|commands)
    }

    /// The revision belongs to the existing runner wakeup channel. It also
    /// covers inputs outside RunnerCommand, such as a resume or queued answer.
    /// None means an older server: retain its reconciliation semantics.
    pub async fn pending_channel_update(
        &self, runner: RunnerId, registration: RegistrationId, seconds:u8,
        known:&[CommandId],
    )->Result<(Vec<RunnerCommand>,Option<u64>),ClientError> {
        self.pending_channel_after(runner,registration,seconds,known,None).await
    }

    pub async fn pending_channel_after(
        &self,runner:RunnerId,registration:RegistrationId,seconds:u8,
        known:&[CommandId],after:Option<u64>,
    )->Result<(Vec<RunnerCommand>,Option<u64>),ClientError> {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(seconds.into());
        let ids = known.iter().map(ToString::to_string).collect::<Vec<_>>().join(",");
        let request = self.http
                .get(format!("{}/v1/runners/{runner}/commands", self.base))
                .header(RUNNER_HEADER, registration.to_string())
                .query(&[("wait_seconds", seconds)])
                .query(&[("known", ids)])
                .timeout(Duration::from_secs(if seconds>0 {3605} else {5}));
        let request=if seconds>0 {request.header(reqwest::header::ACCEPT,"text/event-stream")} else {request};
        let request=if let Some(after)=after {request.query(&[("after_revision",after)])} else {request};
        let response=request.send().await;
        let revision=response.as_ref().ok().and_then(|response|
            response.headers().get("x-factory-command-revision")?.to_str().ok()?.parse().ok());
        if response.as_ref().is_ok_and(|r|r.status().is_success()
            && r.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v|v.to_str().ok())
                .is_some_and(|v|v.split(';').next()==Some("text/event-stream"))) {
            self.command_changes.publish(runner,registration,revision);
            let (commands,revision):(Vec<RunnerCommand>,u64)=live::queue_value(response.map_err(|_|ClientError::Transport)?).await?;
            self.command_changes.publish(runner,registration,Some(revision));
            return Ok((commands,Some(revision)));
        }
        let legacy = response.as_ref().is_ok_and(|r| !r.headers().contains_key("x-factory-command-wakeup"));
        let commands: Vec<RunnerCommand> = Self::decode(response).await?;
        // A JSON-only factory may expose command revisions but still rely on
        // periodic reconciliation for older non-command inputs.
        if seconds>0 {self.command_changes.publish(runner,registration,None);}
        if legacy && commands.iter().all(|c| known.contains(&c.id)) {
            tokio::time::sleep_until(deadline).await;
        }
        Ok((commands,revision))
    }

    pub async fn acknowledge(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &AckCommand,
    ) -> Result<RunnerCommand, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/ack",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn command_result(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &CommandResult,
    ) -> Result<RunnerCommand, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/result",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn pending_publication_recoveries(
        &self, runner: RunnerId, registration: RegistrationId,
    ) -> Result<Vec<CommandId>, ClientError> {
        self.queue(format!("/v1/runners/{runner}/publication-recovery"),registration,
            |ids:&Vec<CommandId>|!ids.is_empty()).await
    }

    pub async fn publication_recovery(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId, grant_id: RequestId,
    ) -> Result<bool, ClientError> {
        Self::decode(self.http.put(format!("{}/v1/runners/{runner}/commands/{id}/publication-recovery", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(&PublicationRecoveryClaim { grant_id }).send().await).await
    }

    pub async fn pending_review_snapshot_recoveries(
        &self, runner: RunnerId, registration: RegistrationId,
    ) -> Result<Vec<CommandId>, ClientError> {
        self.queue(format!("/v1/runners/{runner}/review-snapshot-recovery"),registration,
            |ids:&Vec<CommandId>|!ids.is_empty()).await
    }

    pub async fn review_snapshot_recovery(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId, grant_id: RequestId,
    ) -> Result<bool, ClientError> {
        Self::decode(self.http.put(format!("{}/v1/runners/{runner}/commands/{id}/review-snapshot-recovery", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(&PublicationRecoveryClaim { grant_id }).send().await).await
    }

    pub async fn report_recovered_review_snapshot(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &ReportRecoveredReviewSnapshot,
    ) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/commands/{id}/review-snapshot-recovery", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }

    pub async fn pending_draft_reset(&self, runner: RunnerId, registration: RegistrationId) -> Result<Option<DraftReset>, ClientError> {
        self.queue(format!("/v1/runners/{runner}/draft-reset"),registration,Option::is_some).await
    }

    pub async fn confirm_draft_reset(&self, runner: RunnerId, registration: RegistrationId, request: RequestId) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/draft-reset/{request}", self.base))
            .header(RUNNER_HEADER, registration.to_string()).send().await).await
    }

    pub async fn release_publication_recovery(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId, grant_id: RequestId,
    ) -> Result<(), ClientError> {
        self.release_failed_publication_recovery(runner, registration, id, grant_id, None).await
    }

    pub async fn release_failed_publication_recovery(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId, grant_id: RequestId,
        error: Option<String>,
    ) -> Result<(), ClientError> {
        Self::decode(self.http.delete(format!("{}/v1/runners/{runner}/commands/{id}/publication-recovery", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(&PublicationRecoveryRelease { grant_id, error }).send().await).await
    }

    pub async fn report_recovered_publication(
        &self, runner: RunnerId, registration: RegistrationId, id: CommandId,
        body: &ReportRecoveredPublication,
    ) -> Result<(), ClientError> {
        Self::decode(self.http.post(format!("{}/v1/runners/{runner}/commands/{id}/publication-recovery", self.base))
            .header(RUNNER_HEADER, registration.to_string()).json(body).send().await).await
    }
}
