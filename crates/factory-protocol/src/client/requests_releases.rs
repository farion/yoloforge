//! Release jobs, Git tags and release returns.
use super::*;

impl FactoryClient {
    pub async fn listen_for_release(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        observations: &[releases::Observation],
    ) -> Result<Option<releases::Job>, ClientError> {
        self.waiting_for_work(20)
            .queue_request(
                self.streams
                    .post(format!("{}/v1/runners/{runner}/releases/listen", self.base))
                    .json(observations),
                registration,
            )
            .await
    }

    pub async fn update_release(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        id: RequestId,
        update: &releases::Update,
    ) -> Result<releases::Directive, ClientError> {
        // Progress reports share the runner's 30-second bounded retry window.
        // Allow a busy build host time to respond without losing the lease.
        let timeout = if update.finish == Some(releases::Status::Succeeded) {
            25
        } else {
            8
        };
        Self::decode(
            self.http
                .post(format!("{}/v1/runners/{runner}/releases/{id}", self.base))
                .header(RUNNER_HEADER, registration.to_string())
                .timeout(Duration::from_secs(timeout))
                .json(update)
                .send()
                .await,
        )
        .await
    }

    /// Bidirectional, event-driven tag sync, including tag-only changes at an
    /// unchanged main. Never fetch an external remote or modify working files.
    pub async fn sync_git_tags(
        &self,
        project: ProjectId,
        runner: Option<(RunnerId, RegistrationId)>,
        repo: &std::path::Path,
        git: factory_platform::git_tags::Git,
    ) -> Result<()> {
        use factory_platform::git_tags as tags;
        let endpoint = match runner {
            Some((runner, _)) => {
                format!("{}/v1/runners/{runner}/sync/{project}/git-tags", self.base)
            }
            None => format!("{}/v1/projects/{project}/git-tags", self.base),
        };
        let request = |method| {
            let request = self.bundles.request(method, &endpoint);
            match runner {
                Some((_, reg)) => request.header(RUNNER_HEADER, reg.to_string()),
                None => request,
            }
        };
        let mut remote: project_sync::TagState =
            Self::decode(request(reqwest::Method::GET).send().await).await?;
        let path = repo.to_path_buf();
        let local = tokio::task::spawn_blocking(move || tags::list(&path, git)).await??;
        let outgoing = tags::additions(&local, &remote.tags)?;
        // Check both directions before writing any tags.
        tags::additions(&remote.tags, &local)?;
        if !outgoing.is_empty() {
            let missing: tags::Tags =
                Self::decode(request(reqwest::Method::PATCH).json(&outgoing).send().await).await?;
            if !missing.is_empty() {
                self.push_git_objects(
                    project,
                    runner,
                    repo,
                    &missing.values().cloned().collect::<Vec<_>>(),
                )
                .await?;
                let still_missing: tags::Tags =
                    Self::decode(request(reqwest::Method::PATCH).json(&outgoing).send().await)
                        .await?;
                ensure!(
                    still_missing.is_empty(),
                    "Factory tag objects missing after native Git push"
                );
            }
            remote = Self::decode(request(reqwest::Method::GET).send().await).await?;
        }
        let incoming = tags::additions(&remote.tags, &local)?;
        let path = repo.to_path_buf();
        let known = tokio::task::spawn_blocking(move || -> Result<tags::Tags> {
            let known = tags::available(&path, &incoming, git);
            tags::publish(&path, &known, git)?;
            Ok(known)
        })
        .await??;
        let incoming = tags::additions(&remote.tags, &local)?;
        let incoming = tags::additions(&incoming, &known)?;
        self.fetch_git_tags(project, runner, repo, &incoming)
            .await?;
        Ok(())
    }

    /// One-way release-result transport. A retained release checkout must never
    /// import newer project tags or return unrelated inherited/partial tags.
    pub async fn return_git_tags(
        &self,
        project: ProjectId,
        runner: RunnerId,
        registration: RegistrationId,
        repo: &std::path::Path,
        selected: factory_platform::git_tags::Tags,
        _git: factory_platform::git_tags::Git,
    ) -> Result<()> {
        use factory_platform::git_tags as tags;
        if selected.is_empty() {
            return Ok(());
        }
        let endpoint = format!("{}/v1/runners/{runner}/sync/{project}/git-tags", self.base);
        let request = |method| {
            self.bundles
                .request(method, &endpoint)
                .header(RUNNER_HEADER, registration.to_string())
        };
        let remote: project_sync::TagState =
            Self::decode(request(reqwest::Method::GET).send().await).await?;
        let outgoing = tags::additions(&selected, &remote.tags)?;
        if !outgoing.is_empty() {
            let missing: tags::Tags =
                Self::decode(request(reqwest::Method::PATCH).json(&outgoing).send().await).await?;
            ensure!(
                missing
                    .iter()
                    .all(|(name, oid)| outgoing.get(name) == Some(oid)),
                "Factory requested tags outside the release result"
            );
            if !missing.is_empty() {
                self.push_git_objects(
                    project,
                    Some((runner, registration)),
                    repo,
                    &missing.values().cloned().collect::<Vec<_>>(),
                )
                .await?;
                let still_missing: tags::Tags =
                    Self::decode(request(reqwest::Method::PATCH).json(&outgoing).send().await)
                        .await?;
                ensure!(
                    still_missing.is_empty(),
                    "Factory release tag objects missing after native Git push"
                );
                let receipt: project_sync::TagState =
                    Self::decode(request(reqwest::Method::GET).send().await).await?;
                ensure!(
                    selected
                        .iter()
                        .all(|(name, oid)| receipt.tags.get(name) == Some(oid)),
                    "Factory release tag receipt missing"
                );
            }
        }
        Ok(())
    }

    pub async fn pending_release_returns(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
    ) -> Result<Vec<releases::ReturnJob>, ClientError> {
        self.queue(
            format!("/v1/runners/{runner}/releases/returns"),
            registration,
        )
        .await
    }

    pub async fn return_release(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        release: RequestId,
        input: &releases::ReturnCommit,
    ) -> Result<releases::ReturnReceipt, ClientError> {
        let request = self
            .http
            .put(format!(
                "{}/v1/runners/{runner}/releases/{release}/return",
                self.base
            ))
            .header(RUNNER_HEADER, registration.to_string())
            .query(input);
        Self::decode(request.body("").send().await).await
    }

    pub async fn release_return_failure(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
        release: RequestId,
        input: &releases::ReturnFailure,
    ) -> Result<(), ClientError> {
        Self::decode(
            self.http
                .post(format!(
                    "{}/v1/runners/{runner}/releases/{release}/return",
                    self.base
                ))
                .header(RUNNER_HEADER, registration.to_string())
                .json(input)
                .send()
                .await,
        )
        .await
    }
}
