//! Session control, prompt delivery, questions and agent observations.
use super::*;

impl FactoryClient {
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
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &SessionPromptQueuePoll,
    ) -> Result<Option<QueuedSessionPrompt>, ClientError> {
        if let Some(result) = self
            .reports
            .report(
                &self.base,
                runner,
                registration,
                id,
                ReportKind::PromptQueue,
                body,
            )
            .await
        {
            return result;
        }
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/prompt-queue",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn poll_session_prompt_steering(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &SessionPromptSteeringPoll,
    ) -> Result<Option<RequestId>, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/prompt-steering",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn poll_prompt_delivery(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &PromptDeliveryPoll,
    ) -> Result<Vec<PromptDeliveryState>, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/prompt-delivery",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn settle_waiting_turn(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &SessionPromptQueuePoll,
    ) -> Result<bool, ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/waiting-turn",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn pending_session_interrupts(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
    ) -> Result<Vec<CommandId>, ClientError> {
        self.waiting_for_work(20)
            .queue(
                format!("/v1/runners/{runner}/session-interrupts"),
                registration,
            )
            .await
    }

    pub async fn poll_session_interrupt(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &SessionInterruptPoll,
    ) -> Result<Option<RequestId>, ClientError> {
        if let Some(result) = self
            .reports
            .report(
                &self.base,
                runner,
                registration,
                id,
                ReportKind::Interrupt,
                body,
            )
            .await
        {
            return result;
        }
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/interrupt",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn poll_session_selection(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &crate::directs::SessionSelectionPoll,
    ) -> Result<Option<crate::directs::SessionSelectionUpdate>, ClientError> {
        if let Some(result) = self
            .reports
            .report(
                &self.base,
                runner,
                registration,
                id,
                ReportKind::Selection,
                body,
            )
            .await
        {
            return result;
        }
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/commands/{id}/selection",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(body)
                .send()
                .await,
        )
        .await
    }

    pub async fn runner_control(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        epoch: u64,
    ) -> Result<Option<StreamControl>, ClientError> {
        if let Some(result) = self
            .reports
            .report(
                &self.base,
                runner,
                registration,
                id,
                ReportKind::Control,
                &serde_json::json!({"epoch":epoch}),
            )
            .await
        {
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
        if let Some(result) = self
            .reports
            .report(
                &self.base,
                runner,
                registration,
                id,
                ReportKind::Questions,
                body,
            )
            .await
        {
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
        if let Some(result) = self
            .reports
            .report(
                &self.base,
                runner,
                registration,
                id,
                ReportKind::Observe,
                body,
            )
            .await
        {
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

    pub async fn observe_agent_report(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: CommandId,
        body: &ObserveAgentReport,
    ) -> Result<RunnerCommand, ClientError> {
        if let Some(result) = self
            .reports
            .report(
                &self.base,
                runner,
                registration,
                id,
                ReportKind::Observe,
                body,
            )
            .await
        {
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
}
