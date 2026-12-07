//! Positive native evidence that an initial prompt has never been admitted.
use super::*;

impl OpenCodeClient {
    /// Read the finite durable log, not just its asynchronously projected messages.
    /// Any event, missing sync marker, read error or unsupported endpoint prevents replay.
    pub async fn session_log_is_empty(&self, session: &str) -> Result<bool> {
        safe_id(session)?;
        let mut response = self.client.get(format!(
            "{}/api/experimental/session/{session}/log?follow=false",
            self.registration.url.trim_end_matches('/'),
        )).basic_auth("opencode", Some(&self.registration.password))
            .send().await.map_err(|_| ObservationReadFailed("OpenCode session log unavailable".into()))?;
        if !response.status().is_success() {
            return Err(ObservationReadFailed(format!("OpenCode session log HTTP {}", response.status().as_u16())).into());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await
            .map_err(|_| ObservationReadFailed("OpenCode session log read failed".into()))? {
            // An empty log is one small sync frame. Never download an entire transcript.
            if bytes.len() + chunk.len() > 16_384 { return Ok(false); }
            bytes.extend_from_slice(&chunk);
        }
        empty_log(session, &bytes)
            .map_err(|_| ObservationReadFailed("Invalid OpenCode session log".into()).into())
    }
}

fn empty_log(session: &str, bytes: &[u8]) -> Result<bool> {
    let text = std::str::from_utf8(bytes)?;
    let mut synced = false;
    for line in text.lines() {
        let Some(data) = line.strip_prefix("data:") else {
            ensure!(line.is_empty() || line.starts_with(':'), "Unexpected log frame");
            continue;
        };
        let event: serde_json::Value = serde_json::from_str(data.trim())?;
        if event["type"] != "log.synced" { return Ok(false); }
        ensure!(event["aggregateID"] == session && !synced, "Unexpected log aggregate");
        let seq = event["seq"].as_u64().context("Missing log sequence")?;
        if seq != 0 { return Ok(false); }
        synced = true;
    }
    ensure!(synced, "Log did not finish syncing");
    Ok(true)
}

#[test]
fn only_a_complete_zero_sequence_native_log_allows_initial_delivery() {
    assert!(empty_log("ses_test", b"data: {\"type\":\"log.synced\",\"aggregateID\":\"ses_test\",\"seq\":0}\n\n").unwrap());
    assert!(!empty_log("ses_test", b"data: {\"type\":\"log.synced\",\"aggregateID\":\"ses_test\",\"seq\":1}\n\n").unwrap());
    assert!(!empty_log("ses_test", b"data: {\"type\":\"session.prompt\",\"seq\":1}\n\n").unwrap());
    for input in [
        "", "data: broken\n\n",
        "data: {\"type\":\"log.synced\",\"aggregateID\":\"ses_other\",\"seq\":0}\n\n",
        "data: {\"type\":\"log.synced\",\"aggregateID\":\"ses_test\"}\n\n",
    ] {
        assert!(empty_log("ses_test", input.as_bytes()).is_err());
    }
}
