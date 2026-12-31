use super::*;

impl OpenCodeClient {
    pub async fn compact(&self, session: &str, id: &str) -> Result<factory_core::CompactionState> {
        use factory_core::CompactionState;
        safe_id(session)?;
        safe_id(id)?;
        let response = self
            .client
            .post(format!(
                "{}/api/session/{session}/compact",
                self.registration.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .json(&serde_json::json!({"id":id,"delivery":"steer"}))
            .send()
            .await
            .map_err(|_| anyhow::anyhow!("Compaction delivery uncertain"))?;
        if matches!(
            response.status(),
            StatusCode::BAD_REQUEST | StatusCode::UNAUTHORIZED | StatusCode::NOT_FOUND
        ) {
            return Ok(CompactionState::Rejected);
        }
        ensure!(
            response.status().is_success(),
            "Compaction admission uncertain"
        );
        let value: serde_json::Value = response
            .json()
            .await
            .map_err(|_| anyhow::anyhow!("Compaction admission response invalid"))?;
        ensure!(
            value["data"]["id"] == id
                && value["data"]["sessionID"] == session
                && value["data"]["type"] == "compaction",
            "Compaction admission identity differs"
        );
        Ok(CompactionState::Admitted)
    }

    pub async fn compaction_state(
        &self,
        session: &str,
        id: &str,
    ) -> Result<factory_core::CompactionState> {
        use factory_core::CompactionState;
        if let Some(message) = self.message(session, id).await? {
            ensure!(
                message["id"] == id
                    && message["type"] == "compaction"
                    && message["reason"] == "manual",
                "Compaction message identity differs"
            );
            return Ok(match message["status"].as_str() {
                Some("running") => CompactionState::Running,
                Some("completed") => CompactionState::Succeeded,
                Some("failed") => CompactionState::Failed,
                _ => anyhow::bail!("Unknown compaction message state"),
            });
        }
        let inbox = self.session_items(session, "inbox").await?;
        if let Some(item) = inbox
            .as_array()
            .context("Invalid compaction inbox")?
            .iter()
            .find(|v| v["id"] == id)
        {
            ensure!(
                item["type"] == "compaction" && item["sessionID"] == session,
                "Compaction inbox identity differs"
            );
            return Ok(CompactionState::Admitted);
        }
        Ok(CompactionState::Unknown)
    }

    /// Lossless projected message page, oldest first. Opaque cursors are not combined with order.
    pub async fn archive_page(
        &self,
        session: &str,
        cursor: Option<&str>,
    ) -> Result<(Vec<serde_json::Value>, Option<String>)> {
        self.archive_page_in_order(session, cursor, "asc").await
    }

    /// Sample the live end of a shared session in chronological order.
    pub async fn live_archive_page(&self, session: &str) -> Result<Vec<serde_json::Value>> {
        let (mut messages, _) = self.archive_page_in_order(session, None, "desc").await?;
        messages.reverse();
        Ok(messages)
    }

    pub(super) async fn archive_page_in_order(
        &self,
        session: &str,
        cursor: Option<&str>,
        order: &str,
    ) -> Result<(Vec<serde_json::Value>, Option<String>)> {
        safe_id(session)?;
        let mut request = self
            .client
            .get(format!(
                "{}/api/session/{session}/message",
                self.registration.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .query(&[("limit", "16"), ("factory_archive", "1")]);
        request = if let Some(cursor) = cursor {
            request.query(&[("cursor", cursor)])
        } else {
            request.query(&[("order", order)])
        };
        let mut response = request.send().await.context(ObservationReadFailed(
            "OpenCode archive transport unavailable".into(),
        ))?;
        if !response.status().is_success() {
            return Err(ObservationReadFailed(format!(
                "OpenCode archive HTTP {}",
                response.status().as_u16()
            ))
            .into());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.context(ObservationReadFailed(
            "OpenCode archive response interrupted".into(),
        ))? {
            ensure!(
                bytes.len() + chunk.len() <= 8 * 1024 * 1024 - 4096,
                "Archive page exceeds 8 MiB; no truncation applied"
            );
            bytes.extend_from_slice(&chunk);
        }
        let value: serde_json::Value = serde_json::from_slice(&bytes)?;
        let mut messages = value["data"]
            .as_array()
            .context("Archive messages missing")?
            .clone();
        ensure!(messages.len() <= 16, "Archive page limit exceeded");
        ensure!(
            messages
                .iter()
                .all(|m| m["type"] != factory_core::conversation_order::BODY_REFERENCE),
            "Reserved archive transport reference in native message"
        );
        let cursors = value["cursor"]
            .as_object()
            .context("Archive cursor missing")?;
        let next = match cursors.get("next") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(s)) if s.len() <= 4096 => Some(s.clone()),
            _ => anyhow::bail!("Invalid archive cursor"),
        };
        ensure!(
            next.as_deref() != cursor || next.is_none(),
            "Archive cursor did not advance"
        );
        self.attach_positions(&value, &mut messages)?;
        Ok((messages, next))
    }

    /// Newest page only; return oldest-to-newest for display. Never interpret a failed read as empty.
    pub async fn excerpt(
        &self,
        session: &str,
        prompt_id: &str,
    ) -> Result<(Vec<factory_core::ExcerptMessage>, bool, Option<String>)> {
        safe_id(session)?;
        let mut response = self
            .client
            .get(format!(
                "{}/api/session/{session}/message?order=desc&limit=32",
                self.registration.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .send()
            .await
            .context(ObservationReadFailed(
                "OpenCode excerpt transport unavailable".into(),
            ))?;
        if !response.status().is_success() {
            return Err(ObservationReadFailed(format!(
                "OpenCode excerpt HTTP {}",
                response.status().as_u16()
            ))
            .into());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.context(ObservationReadFailed(
            "OpenCode excerpt response interrupted".into(),
        ))? {
            ensure!(
                bytes.len() + chunk.len() <= 8 * 1024 * 1024,
                "Session excerpt response too large"
            );
            bytes.extend_from_slice(&chunk);
        }
        let page = serde_json::from_slice(&bytes)?;
        let older_prompt_confirmed = excerpt::prompt_may_be_on_older_page(&page)
            && self
                .message(session, prompt_id)
                .await
                .ok()
                .flatten()
                .is_some_and(|message| message["id"] == prompt_id && message["type"] == "user");
        let activity = excerpt::activity(&page, prompt_id, older_prompt_confirmed);
        let (messages, older_omitted) = excerpt::project(page)?;
        Ok((messages, older_omitted, activity))
    }

    pub async fn interrupt(&self, session: &str) -> Result<()> {
        safe_id(session)?;
        self.request(
            Method::POST,
            &format!("/api/session/{session}/interrupt?resume=false"),
            None,
        )
        .await?;
        Ok(())
    }

    /// Stop the running turn without automatically resuming pending input.
    /// Explicit interrupt-and-resume delivery uses `interrupt_and_resume` instead.
    pub async fn interrupt_turn(&self, session: &str) -> Result<()> {
        safe_id(session)?;
        let value = self
            .request(
                Method::POST,
                &format!("/api/session/{session}/interrupt?resume=false"),
                None,
            )
            .await?
            .context("Native interruption endpoint is unavailable")?;
        ensure!(
            value["interrupted"]
                .as_bool()
                .or_else(|| value["data"]["interrupted"].as_bool())
                .is_some(),
            "Invalid native interruption response"
        );
        Ok(())
    }

    /// A retry must stop only the turn pinned before the first delivery attempt.
    /// In particular, a lost response is not permission to stop a newer turn.
    pub async fn interrupt_turn_if_current(&self, session: &str, busy: f64) -> Result<()> {
        let current = self
            .session(session)
            .await?
            .context("OpenCode interrupt session missing")?;
        ensure!(
            current["id"] == session,
            "OpenCode interrupt session identity differs"
        );
        // Only a positively identified newer turn supersedes the pinned stop.
        // A missing projection is not a newer turn: suppressing delivery here
        // would let the caller settle ESC without ever contacting the stop API.
        // The native endpoint itself handles idle as a no-op.
        if current
            .pointer("/time/busy")
            .and_then(serde_json::Value::as_f64)
            .is_none_or(|current| current <= busy)
        {
            self.interrupt_turn(session).await?;
        }
        Ok(())
    }

    pub async fn question_detail(
        &self,
        session: &str,
        kind: QuestionKind,
        id: &str,
    ) -> Result<Option<serde_json::Value>> {
        safe_id(session)?;
        safe_id(id)?;
        let resource = match kind {
            QuestionKind::Form => "form",
            QuestionKind::Permission => "permission",
        };
        Ok(self
            .request(
                Method::GET,
                &format!("/api/session/{session}/{resource}/{id}"),
                None,
            )
            .await?
            .map(|v| v["data"].clone()))
    }

    pub async fn reply_question(
        &self,
        session: &str,
        kind: QuestionKind,
        id: &str,
        answer: &serde_json::Value,
    ) -> Result<QuestionState> {
        safe_id(session)?;
        safe_id(id)?;
        let resource = match kind {
            QuestionKind::Form => "form",
            QuestionKind::Permission => "permission",
        };
        let body = if kind == QuestionKind::Form {
            serde_json::json!({"answer":answer})
        } else {
            answer.clone()
        };
        let response = self
            .client
            .post(format!(
                "{}/api/session/{session}/{resource}/{id}/reply",
                self.registration.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .json(&body)
            .send()
            .await
            .map_err(|_| anyhow::anyhow!("Question reply transport uncertain"))?;
        Ok(if response.status().is_success() {
            QuestionState::Answered
        } else if response.status() == StatusCode::BAD_REQUEST {
            QuestionState::Rejected
        } else {
            QuestionState::Unknown
        })
    }
}
