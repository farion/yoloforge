use super::*;

#[cfg(test)]
#[path = "../tests/unit/large_prompt_images.rs"]
mod large_prompt_images;

impl OpenCodeClient {
    pub async fn prompt(&self, session: &str, id: &str, text: &str) -> Result<()> {
        self.prompt_with_images(session, id, text, &[]).await
    }

    pub async fn prompt_with_images(
        &self,
        session: &str,
        id: &str,
        text: &str,
        images: &[factory_core::PromptImage],
    ) -> Result<()> {
        self.prompt_with_files(session, id, text, images, &[]).await
    }

    pub async fn prompt_with_files(
        &self,
        session: &str,
        id: &str,
        text: &str,
        images: &[factory_core::PromptImage],
        files: &[factory_core::PromptFile],
    ) -> Result<()> {
        self.submit_prompt(session, id, text, images, files, false, false, true)
            .await
    }

    pub async fn queue_prompt_with_files(
        &self,
        session: &str,
        id: &str,
        text: &str,
        images: &[factory_core::PromptImage],
        files: &[factory_core::PromptFile],
    ) -> Result<()> {
        self.submit_prompt(session, id, text, images, files, true, false, true)
            .await
    }

    /// Runner already verified and materialized files; text contains their usable local paths.
    /// Preserve original digests for receipt reconciliation, but do not send opaque binaries
    /// to the model provider as native attachments.
    pub async fn prompt_with_materialized_files(
        &self,
        session: &str,
        id: &str,
        text: &str,
        images: &[factory_core::PromptImage],
        files: &[factory_core::PromptFile],
        queue: bool,
    ) -> Result<()> {
        self.submit_prompt(session, id, text, images, files, queue, true, true)
            .await
    }

    /// Admit input without starting execution. The caller must explicitly wake
    /// this exact item after checking for cancellation.
    pub async fn stage_materialized_prompt(
        &self,
        session: &str,
        id: &str,
        text: &str,
        images: &[factory_core::PromptImage],
        files: &[factory_core::PromptFile],
    ) -> Result<()> {
        self.submit_prompt(session, id, text, images, files, true, true, false)
            .await
    }

    pub(super) async fn submit_prompt(
        &self,
        session: &str,
        id: &str,
        text: &str,
        images: &[factory_core::PromptImage],
        files: &[factory_core::PromptFile],
        queue: bool,
        materialized: bool,
        resume: bool,
    ) -> Result<()> {
        safe_id(session)?;
        safe_id(id)?;
        factory_core::validate_assembled_images(images).map_err(anyhow::Error::msg)?;
        factory_core::validate_files(files).map_err(anyhow::Error::msg)?;
        let mut body = serde_json::json!({"id":id,"text":text});
        if !resume {
            body["resume"] = serde_json::json!(false);
        }
        body["delivery"] = serde_json::json!(if queue { "queue" } else { "steer" });
        if !images.is_empty() || !files.is_empty() {
            body["files"] = serde_json::json!(images
                .iter()
                .map(|i| serde_json::json!({"uri":i.uri(),"name":i.name}))
                .chain(
                    files
                        .iter()
                        .filter(|f| !materialized
                            || ((f.mime.starts_with("text/")
                                || matches!(
                                    f.mime.as_str(),
                                    "application/pdf" | "application/json"
                                ))
                                && f.data.len() <= 4 * 1024 * 1024 * 4 / 3 + 4))
                        .map(|f| serde_json::json!({"uri":f.uri(),"name":f.name}))
                )
                .collect::<Vec<_>>());
            body["metadata"] =
                serde_json::json!({"factory_images":factory_core::image_digest(images)});
            if !files.is_empty() {
                body["metadata"]["factory_files"] =
                    serde_json::json!(factory_core::files_digest(files));
            }
        }
        let value = self
            .request(
                Method::POST,
                &format!("/api/session/{session}/prompt"),
                Some(body),
            )
            .await?;
        ensure!(
            value
                .as_ref()
                .and_then(|v| v.pointer("/data/id"))
                .and_then(|v| v.as_str())
                == Some(id),
            "Prompt admission not confirmed"
        );
        ensure!(
            value
                .as_ref()
                .and_then(|v| v.pointer("/data/payload/text"))
                .and_then(|v| v.as_str())
                == Some(text),
            "Prompt payload differs"
        );
        Ok(())
    }

    pub async fn steer_inbox_prompt(&self, session: &str, id: &str) -> Result<bool> {
        self.set_inbox_prompt_delivery(session, id, "steer").await
    }

    /// Change custody of the existing inbox item, never submit another message.
    /// A missing item may already have been consumed; callers must reconcile history.
    pub async fn set_inbox_prompt_delivery(
        &self,
        session: &str,
        id: &str,
        delivery: &str,
    ) -> Result<bool> {
        safe_id(session)?;
        safe_id(id)?;
        ensure!(
            matches!(delivery, "queue" | "steer"),
            "Invalid inbox delivery"
        );
        let inbox = self.session_items(session, "inbox").await?;
        let item = inbox
            .as_array()
            .context("Invalid OpenCode inbox")?
            .iter()
            .find(|item| item["id"] == id);
        let Some(item) = item else { return Ok(false) };
        if item["delivery"] == delivery {
            return self
                .resume_existing_inbox_prompt(session, id, delivery, item)
                .await;
        }
        // Native PATCH is a transition, not an idempotent setter: repeating
        // steer -> steer (or queue -> queue) returns 409 in OpenCode 2.4.1.
        let response = self
            .client
            .patch(format!(
                "{}/api/session/{session}/inbox/{id}",
                self.registration.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .json(&serde_json::json!({"delivery":delivery}))
            .send()
            .await?;
        if response.status().is_success() {
            return Ok(true);
        }
        if matches!(
            response.status(),
            StatusCode::CONFLICT | StatusCode::NOT_FOUND
        ) {
            // Execution or another delivery pass can consume/change this item
            // between GET and PATCH. Reconcile only this identity, never replay it.
            let inbox = self.session_items(session, "inbox").await?;
            let item = inbox
                .as_array()
                .context("Invalid OpenCode inbox")?
                .iter()
                .find(|item| item["id"] == id);
            let Some(item) = item else { return Ok(false) };
            if item["delivery"] == delivery {
                return self
                    .resume_existing_inbox_prompt(session, id, delivery, item)
                    .await;
            }
        }
        anyhow::bail!(
            "OpenCode inbox delivery HTTP {}",
            response.status().as_u16()
        )
    }

    pub(super) async fn resume_existing_inbox_prompt(
        &self,
        session: &str,
        id: &str,
        delivery: &str,
        item: &serde_json::Value,
    ) -> Result<bool> {
        if delivery == "queue" {
            return Ok(true);
        }
        ensure!(
            item["type"] == "user",
            "Only user prompts support idempotent inbox wake"
        );
        // Native prompt admission reconciles the SAME ID and wakes execution.
        // Keep the entire original payload, including native attachments.
        let mut body = item["payload"].clone();
        ensure!(body.is_object(), "Invalid OpenCode inbox payload");
        body["id"] = serde_json::json!(id);
        body["delivery"] = serde_json::json!(delivery);
        body["resume"] = serde_json::json!(true);
        let receipt = self
            .request(
                Method::POST,
                &format!("/api/session/{session}/prompt"),
                Some(body),
            )
            .await?;
        ensure!(
            receipt
                .as_ref()
                .is_some_and(|value| value["data"]["id"] == id
                    && value["data"]["payload"] == item["payload"]),
            "OpenCode inbox wake receipt differs"
        );
        Ok(true)
    }

    /// Native interruption preserves changes and resumes only steering/control input.
    /// External work is not guaranteed to stop when this request completes.
    pub async fn interrupt_and_resume(&self, session: &str) -> Result<bool> {
        safe_id(session)?;
        let value = self
            .request(
                Method::POST,
                &format!("/api/session/{session}/interrupt?resume=true"),
                None,
            )
            .await?
            .context("Native interruption endpoint is unavailable")?;
        value["interrupted"]
            .as_bool()
            .or_else(|| value["data"]["interrupted"].as_bool())
            .context("Invalid native interruption response")
    }

    pub async fn cancel_inbox_prompt(&self, session: &str, id: &str) -> Result<()> {
        safe_id(session)?;
        safe_id(id)?;
        self.request(
            Method::DELETE,
            &format!("/api/session/{session}/inbox/{id}"),
            None,
        )
        .await?;
        Ok(())
    }

    pub async fn message(&self, session: &str, id: &str) -> Result<Option<serde_json::Value>> {
        safe_id(session)?;
        safe_id(id)?;
        Ok(self
            .request(
                Method::GET,
                &format!("/api/session/{session}/message/{id}"),
                None,
            )
            .await?
            .map(|v| v["data"].clone()))
    }

    pub async fn session_items(&self, session: &str, kind: &str) -> Result<serde_json::Value> {
        safe_id(session)?;
        ensure!(
            matches!(
                kind,
                "inbox"
                    | "form"
                    | "permission"
                    | "message?limit=1"
                    | "message?type=assistant&order=desc&limit=1"
                    | "message?order=desc&limit=8"
            ),
            "Invalid session resource"
        );
        let value = self
            .request(Method::GET, &format!("/api/session/{session}/{kind}"), None)
            .await?
            .ok_or_else(|| {
                RequestFailure::new(
                    StatusCode::NOT_FOUND,
                    Method::GET,
                    &format!("/api/session/{session}/{kind}"),
                    &[],
                )
            })?;
        ensure!(
            value["data"].is_array(),
            "Invalid session resource response"
        );
        Ok(value["data"].clone())
    }

    pub async fn active(&self, session: &str) -> Result<bool> {
        let value = self
            .request(Method::GET, "/api/session/active", None)
            .await?
            .ok_or_else(|| anyhow::anyhow!("Active sessions unavailable"))?;
        let data = value["data"]
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("Invalid active sessions response"))?;
        Ok(data.contains_key(session))
    }
}
