use super::{ClientError, FactoryClient, RUNNER_HEADER};
use crate::{RegistrationId, RunnerId};
use std::time::Duration;

/// Continuous registration transport. Queue deliveries never close this stream.
pub struct RunnerPresence {
    response: reqwest::Response,
}

#[derive(Debug)]
pub enum PresenceError {
    Closed,
    IdleTimeout,
    Read(reqwest::Error),
}
impl std::fmt::Display for PresenceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Closed => f.write_str("Runner presence stream closed by peer"),
            Self::IdleTimeout => {
                f.write_str("Runner presence received no data or keepalive for 75 seconds")
            }
            Self::Read(error) => {
                write!(f, "Runner presence stream read failed: {error}")?;
                let mut source = std::error::Error::source(error);
                while let Some(cause) = source {
                    write!(f, ": {cause}")?;
                    source = cause.source();
                }
                Ok(())
            }
        }
    }
}
impl std::error::Error for PresenceError {}

impl RunnerPresence {
    pub async fn wait(&mut self) -> Result<(), PresenceError> {
        loop {
            match tokio::time::timeout(Duration::from_secs(75), self.response.chunk()).await {
                Ok(Ok(Some(_))) => {}
                Ok(Ok(None)) => return Err(PresenceError::Closed),
                Ok(Err(error)) if error.is_timeout() => return Err(PresenceError::IdleTimeout),
                Ok(Err(error)) => return Err(PresenceError::Read(error.without_url())),
                Err(_) => return Err(PresenceError::IdleTimeout),
            }
        }
    }
}

impl FactoryClient {
    pub async fn runner_presence(
        &self,
        runner: RunnerId,
        registration: RegistrationId,
    ) -> Result<RunnerPresence, ClientError> {
        let response = self
            .streams
            .get(format!("{}/v1/runners/{runner}/presence", self.base))
            .header(RUNNER_HEADER, registration.to_string())
            .header(reqwest::header::ACCEPT, "text/event-stream")
            .timeout(Duration::from_secs(86_400))
            .send()
            .await
            .map_err(ClientError::request)?;
        if !response.status().is_success() {
            Self::decode::<serde_json::Value>(Ok(response)).await?;
            return Err(ClientError::InvalidResponse);
        }
        if !response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.split(';').next() == Some("text/event-stream"))
        {
            return Err(ClientError::InvalidResponse);
        }
        Ok(RunnerPresence { response })
    }
}

#[cfg(test)]
#[path = "../../tests/unit/client/runner_presence_tests.rs"]
mod tests;
