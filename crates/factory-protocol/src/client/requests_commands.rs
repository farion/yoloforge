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
        self.pending_channel(runner, registration, seconds, &[])
            .await
    }

    /// Keep a receive request open even when there are known active commands.
    /// The deadline reconciles transport/assignment state; callers with native
    /// events do not treat an unchanged response as another execution pass.
    pub async fn pending_channel(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        seconds: u8,
        known: &[CommandId],
    ) -> Result<Vec<RunnerCommand>, ClientError> {
        self.pending_channel_update(runner, registration, seconds, known)
            .await
            .map(|(commands, _)| commands)
    }

    /// The revision belongs to the existing runner wakeup channel. It also
    /// covers inputs outside RunnerCommand, such as a resume or queued answer.
    pub async fn pending_channel_update(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        seconds: u8,
        known: &[CommandId],
    ) -> Result<(Vec<RunnerCommand>, Option<u64>), ClientError> {
        self.pending_channel_after(runner, registration, seconds, known, None)
            .await
    }

    pub async fn pending_channel_after(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        seconds: u8,
        known: &[CommandId],
        after: Option<u64>,
    ) -> Result<(Vec<RunnerCommand>, Option<u64>), ClientError> {
        self.pending_scoped(runner, registration, seconds, known, after)
            .await
            .map(|(commands, revision, _)| (commands, revision))
    }

    pub async fn pending_scoped(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        seconds: u8,
        known: &[CommandId],
        after: Option<u64>,
    ) -> Result<(Vec<RunnerCommand>, Option<u64>, Option<Vec<CommandId>>), ClientError> {
        let ids = known
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let http = if seconds > 0 {
            &self.streams
        } else {
            &self.http
        };
        let request = http
            .get(format!("{}/v1/runners/{runner}/commands", self.base))
            .header(RUNNER_HEADER, registration.to_string())
            .query(&[("wait_seconds", seconds)])
            .query(&[("known", ids)])
            .timeout(Duration::from_secs(if seconds > 0 { 3605 } else { 5 }));
        let request = if seconds > 0 {
            request
                .header(reqwest::header::ACCEPT, "text/event-stream")
                .header("x-factory-command-scope", "1")
        } else {
            request
        };
        let request = if let Some(after) = after {
            request.query(&[("after_revision", after)])
        } else {
            request
        };
        let response = request.send().await;
        let revision = response.as_ref().ok().and_then(|response| {
            response
                .headers()
                .get("x-factory-command-revision")?
                .to_str()
                .ok()?
                .parse()
                .ok()
        });
        if response.as_ref().is_ok_and(|r| {
            r.status().is_success()
                && r.headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|v| v.split(';').next() == Some("text/event-stream"))
        }) {
            self.command_changes.publish(runner, registration, revision);
            let response = response.map_err(ClientError::request)?;
            let (commands, revision, changed): (Vec<RunnerCommand>, u64, Option<Vec<CommandId>>) =
                if response
                    .headers()
                    .get("x-factory-command-scope")
                    .is_some_and(|value| value == "1")
                {
                    live::queue_value(response).await?
                } else {
                    let (commands, revision) = live::queue_value(response).await?;
                    (commands, revision, None)
                };
            self.command_changes.publish_scoped(
                runner,
                registration,
                Some(revision),
                after,
                changed.as_deref(),
            );
            return Ok((commands, Some(revision), changed));
        }
        if seconds > 0
            && response
                .as_ref()
                .is_ok_and(|response| response.status().is_success())
        {
            return Err(ClientError::InvalidResponse);
        }
        let commands: Vec<RunnerCommand> = Self::decode(response).await?;
        let revision = revision.ok_or(ClientError::InvalidResponse)?;
        Ok((commands, Some(revision), None))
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
        &self,
        runner: RunnerId,
        registration: RegistrationId,
    ) -> Result<Vec<CommandId>, ClientError> {
        self.queue(
            format!("/v1/runners/{runner}/publication-recovery"),
            registration,
        )
        .await
    }

    pub async fn publication_recovery(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        grant_id: RequestId,
    ) -> Result<bool, ClientError> {
        Self::decode(
            self.http
                .put(format!(
                    "{}/v1/runners/{runner}/commands/{id}/publication-recovery",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(&PublicationRecoveryClaim { grant_id })
                .send()
                .await,
        )
        .await
    }

    pub async fn pending_review_snapshot_recoveries(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
    ) -> Result<Vec<CommandId>, ClientError> {
        self.queue(
            format!("/v1/runners/{runner}/review-snapshot-recovery"),
            registration,
        )
        .await
    }

    pub async fn review_snapshot_recovery(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        grant_id: RequestId,
    ) -> Result<bool, ClientError> {
        Self::decode(
            self.http
                .put(format!(
                    "{}/v1/runners/{runner}/commands/{id}/review-snapshot-recovery",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(&PublicationRecoveryClaim { grant_id })
                .send()
                .await,
        )
        .await
    }

    pub async fn report_recovered_review_snapshot(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ReportRecoveredReviewSnapshot,
    ) -> Result<(), ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/review-snapshot-recovery",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn pending_draft_reset(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
    ) -> Result<Option<DraftReset>, ClientError> {
        self.queue(format!("/v1/runners/{runner}/draft-reset"), registration)
            .await
    }

    pub async fn confirm_draft_reset(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        request: RequestId,
    ) -> Result<(), ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/draft-reset/{request}",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .send()
                .await,
        )
        .await
    }

    pub async fn release_publication_recovery(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        grant_id: RequestId,
    ) -> Result<(), ClientError> {
        self.release_failed_publication_recovery(runner, registration, id, grant_id, None)
            .await
    }

    pub async fn release_failed_publication_recovery(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        grant_id: RequestId,
        error: Option<String>,
    ) -> Result<(), ClientError> {
        Self::decode(
            self.http
                .delete(format!(
                    "{}/v1/runners/{runner}/commands/{id}/publication-recovery",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(&PublicationRecoveryRelease { grant_id, error })
                .send()
                .await,
        )
        .await
    }

    pub async fn report_recovered_publication(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ReportRecoveredPublication,
    ) -> Result<(), ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/publication-recovery",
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
