use super::{ClientError,FactoryClient,RUNNER_HEADER};
use crate::{RegistrationId,RunnerId};
use std::time::Duration;

/// Continuous registration transport. Queue deliveries never close this stream.
pub struct RunnerPresence {response:reqwest::Response}
impl RunnerPresence {
    pub async fn wait(&mut self)->Result<(),ClientError> {
        loop {
            match tokio::time::timeout(Duration::from_secs(75),self.response.chunk()).await {
                Ok(Ok(Some(_)))=>{},
                _=>return Err(ClientError::Transport),
            }
        }
    }
}

impl FactoryClient {
    pub async fn runner_presence(&self,runner:RunnerId,registration:RegistrationId)
        ->Result<RunnerPresence,ClientError> {
        let response=self.http.get(format!("{}/v1/runners/{runner}/presence",self.base))
            .header(RUNNER_HEADER,registration.to_string()).header(reqwest::header::ACCEPT,"text/event-stream")
            .timeout(Duration::from_secs(86_400)).send().await.map_err(|_|ClientError::Transport)?;
        if !response.status().is_success() {
            Self::decode::<serde_json::Value>(Ok(response)).await?;
            return Err(ClientError::InvalidResponse);
        }
        if !response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v|v.to_str().ok())
            .is_some_and(|v|v.split(';').next()==Some("text/event-stream")) {
            return Err(ClientError::InvalidResponse);
        }
        Ok(RunnerPresence {response})
    }
}

#[cfg(test)]
#[path = "../../tests/unit/client/runner_presence_tests.rs"]
mod tests;
