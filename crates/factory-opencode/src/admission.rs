//! Native admission and ID-stable recovery. Failed reads never authorize a send.
use super::*;

impl OpenCodeClient {
    /// Recover a manual prompt after a lost/failed POST without changing its
    /// identity. Native admission deduplicates by ID. Every read must succeed;
    /// an active turn is never interrupted to recover a missing input.
    pub async fn reconcile_materialized_prompt(
        &self,
        session: &str,
        message: &str,
        prompt: &str,
        images: &[factory_core::PromptImage],
        files: &[factory_core::PromptFile],
    ) -> Result<bool> {
        self.reconcile_interactive_prompt(session, message, prompt, images, files, false, true)
            .await
    }

    /// Both executors use the same read-before-send and immutable input check.
    /// Materialization is a workspace policy, not a second admission protocol.
    pub async fn reconcile_interactive_prompt(
        &self,
        session: &str,
        message: &str,
        prompt: &str,
        images: &[factory_core::PromptImage],
        files: &[factory_core::PromptFile],
        queue: bool,
        materialized: bool,
    ) -> Result<bool> {
        self.reconcile_prompt(
            session,
            message,
            prompt,
            images,
            files,
            queue,
            materialized,
            true,
        )
        .await
    }

    pub async fn reconcile_staged_prompt(
        &self,
        session: &str,
        message: &str,
        prompt: &str,
        images: &[factory_core::PromptImage],
        files: &[factory_core::PromptFile],
        materialized: bool,
    ) -> Result<bool> {
        self.reconcile_prompt(
            session,
            message,
            prompt,
            images,
            files,
            true,
            materialized,
            false,
        )
        .await
    }

    async fn reconcile_prompt(
        &self,
        session: &str,
        message: &str,
        prompt: &str,
        images: &[factory_core::PromptImage],
        files: &[factory_core::PromptFile],
        queue: bool,
        materialized: bool,
        resume: bool,
    ) -> Result<bool> {
        let projected = self.message(session, message).await?;
        let inbox = self.session_items(session, "inbox").await?;
        let pending = inbox
            .as_array()
            .context("Invalid OpenCode inbox")?
            .iter()
            .find(|item| item["id"] == message);
        if let Some(value) = projected
            .as_ref()
            .or_else(|| pending.map(|item| &item["payload"]))
        {
            validate_prompt_input(value, prompt, images, files)?;
            return Ok(true);
        }
        if self.active(session).await? {
            return Ok(false);
        }
        for kind in ["form", "permission"] {
            if !self
                .session_items(session, kind)
                .await?
                .as_array()
                .context("Invalid OpenCode questions")?
                .is_empty()
            {
                return Ok(false);
            }
        }
        if self.active(session).await? {
            return Ok(false);
        }
        self.submit_prompt(
            session,
            message,
            prompt,
            images,
            files,
            queue,
            materialized,
            resume,
        )
        .await?;
        Ok(true)
    }

    /// Read the finite durable log, not just its asynchronously projected messages.
    /// Only session creation at sequence zero may precede the sync marker.
    /// Any later event, missing sync marker or read failure prevents replay.
    pub async fn session_log_is_empty(&self, session: &str) -> Result<bool> {
        safe_id(session)?;
        let mut response = self
            .client
            .get(format!(
                "{}/api/experimental/session/{session}/log?follow=false",
                self.registration.url.trim_end_matches('/'),
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .send()
            .await
            .map_err(|_| ObservationReadFailed("OpenCode session log unavailable".into()))?;
        if !response.status().is_success() {
            return Err(ObservationReadFailed(format!(
                "OpenCode session log HTTP {}",
                response.status().as_u16()
            ))
            .into());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| ObservationReadFailed("OpenCode session log read failed".into()))?
        {
            // Bound the creation/sync frames; never download an entire transcript.
            if bytes.len() + chunk.len() > 16_384 {
                return Ok(false);
            }
            bytes.extend_from_slice(&chunk);
        }
        empty_log(session, &bytes)
            .map_err(|_| ObservationReadFailed("Invalid OpenCode session log".into()).into())
    }
}

pub fn validate_prompt_input(
    value: &serde_json::Value,
    prompt: &str,
    images: &[factory_core::PromptImage],
    files: &[factory_core::PromptFile],
) -> Result<()> {
    ensure!(
        value["text"].as_str() == Some(prompt),
        "Recovered prompt text differs"
    );
    if !images.is_empty() || !files.is_empty() || value["metadata"].get("factory_images").is_some()
    {
        ensure!(
            value["metadata"]["factory_images"] == factory_core::image_digest(images),
            "Recovered prompt images differ"
        );
    }
    if !files.is_empty() || value["metadata"].get("factory_files").is_some() {
        ensure!(
            value["metadata"]["factory_files"] == factory_core::files_digest(files),
            "Recovered prompt files differ"
        );
    }
    Ok(())
}

fn empty_log(session: &str, bytes: &[u8]) -> Result<bool> {
    let text = std::str::from_utf8(bytes)?;
    let mut synced = false;
    let mut created = false;
    for line in text.lines() {
        let Some(data) = line.strip_prefix("data:") else {
            ensure!(
                line.is_empty() || line.starts_with(':'),
                "Unexpected log frame"
            );
            continue;
        };
        let event: serde_json::Value = serde_json::from_str(data.trim())?;
        if event["type"] == "session.created" {
            // OpenCode 2.4 records creation itself at seq=0. It is not a
            // prompt admission or execution. Validate its identity and version
            // rather than treating every freshly created session as used.
            ensure!(!created && !synced, "Unexpected session creation frame");
            ensure!(
                event["durable"]["aggregateID"] == session
                    && event["data"]["sessionID"] == session
                    && event["durable"]["version"].as_u64() == Some(1),
                "Unexpected session creation identity or version"
            );
            if event["durable"]["seq"].as_u64() != Some(0) {
                return Ok(false);
            }
            created = true;
            continue;
        }
        if event["type"] != "log.synced" {
            return Ok(false);
        }
        ensure!(
            event["aggregateID"] == session && !synced,
            "Unexpected log aggregate"
        );
        let seq = event["seq"].as_u64().context("Missing log sequence")?;
        if seq != 0 {
            return Ok(false);
        }
        synced = true;
    }
    ensure!(synced, "Log did not finish syncing");
    Ok(true)
}

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/admission/support/newly_created_native_session_is_not_a_previous_prompt_execution.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/admission/support/only_a_complete_zero_sequence_native_log_allows_initial_delivery.rs"));

#[cfg(test)]
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/unit/admission/support/manual_prompt_recovery_keeps_identity_inputs_and_single_native_admission.rs"));
