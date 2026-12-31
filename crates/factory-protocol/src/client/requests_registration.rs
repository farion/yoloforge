//! Runner enrollment, registration, departure and heartbeat.
use super::*;

impl FactoryClient {
    pub async fn register(&self, body: &RegisterRunner) -> Result<Registration, ClientError> {
        self.register_with_native_boot(body, None).await
    }
    pub async fn register_with_native_boot(
        &self,
        body: &RegisterRunner,
        native_boot: Option<&NativeRunnerBoot>,
    ) -> Result<Registration, ClientError> {
        self.register_with_workspace(body, native_boot, None).await
    }

    pub async fn enroll_runner(
        &self,
        runner: RunnerId,
        name: &str,
    ) -> Result<DeviceCredential, ClientError> {
        Self::decode(
            self.http
                .post(format!("{}/v1/desktop/runners/{runner}/enroll", self.base))
                .json(&RunnerName {
                    name: name.to_owned(),
                })
                .send()
                .await,
        )
        .await
    }

    pub async fn remove_runner(&self, runner: RunnerId) -> Result<(), ClientError> {
        Self::decode(
            self.http
                .delete(format!("{}/v1/desktop/runners/{runner}", self.base))
                .send()
                .await,
        )
        .await
    }

    pub async fn register_with_workspace(
        &self,
        body: &RegisterRunner,
        native_boot: Option<&NativeRunnerBoot>,
        workspace: Option<&std::path::Path>,
    ) -> Result<Registration, ClientError> {
        self.register_successor(body, native_boot, workspace, None)
            .await
    }
    pub async fn register_successor(
        &self,
        body: &RegisterRunner,
        native_boot: Option<&NativeRunnerBoot>,
        workspace: Option<&std::path::Path>,
        previous: Option<RegistrationId>,
    ) -> Result<Registration, ClientError> {
        let mut request = self
            .http
            .post(format!("{}/v1/runners/register", self.base))
            .json(body);
        if let Some(previous) = previous {
            request = request.header(RUNNER_HEADER, previous.to_string());
        }
        if let Some(boot) = native_boot {
            request = request.header(
                NATIVE_RUNNER_BOOT_HEADER,
                format!("{}:{}", boot.machine, boot.boot),
            );
        }
        // Quote the workspace path to escape control bytes in the header.
        if let Some(path) = workspace
            .and_then(|path| path.to_str())
            .filter(|path| path.len() <= 2048)
        {
            if let Ok(value) = serde_json::to_string(path) {
                request = request.header(RUNNER_WORKSPACE_HEADER, value);
            }
        }
        let response = request.send().await.map_err(ClientError::request)?;
        let gzip = response
            .headers()
            .get(header::ACCEPT_ENCODING)
            .is_some_and(|v| v == "gzip");
        let reports = response
            .headers()
            .get(REPORT_STREAM_HEADER)
            .is_some_and(|v| v == "1");
        let registration = Self::decode(Ok(response)).await?;
        self.reports.enable(reports);
        self.gzip_reports
            .store(gzip, std::sync::atomic::Ordering::Relaxed);
        Ok(registration)
    }
    /// Releases this instance's registration on shutdown.
    pub async fn depart(
        &self,
        id: RunnerId,
        registration: RegistrationId,
    ) -> Result<(), ClientError> {
        let response = self
            .http
            .delete(format!(
                "{}/v1/runners/{id}/registrations/{registration}",
                self.base
            ))
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .map_err(ClientError::request)?;
        let status = response.status();
        if status.is_success() {
            Ok(())
        } else {
            Err(ClientError::Http {
                status,
                code: None,
                current_revision: None,
                detail: None,
            })
        }
    }
    pub async fn heartbeat(
        &self,
        id: RunnerId,
        body: &Heartbeat,
    ) -> Result<Registration, ClientError> {
        let started = std::time::Instant::now();
        let result = Self::decode(
            self.with_ping(
                self.http
                    .post(format!("{}/v1/runners/{id}/heartbeat", self.base))
                    .timeout(Duration::from_secs(15))
                    .json(body),
            )
            .send()
            .await,
        )
        .await;
        if result.is_ok() {
            self.record_ping(started);
        }
        result
    }
}
