use super::*;

impl OpenCodeClient {
    /// OpenCode can materialize the omitted model variant as the native
    /// "default" sentinel. "none" is a distinct, explicit reasoning choice.
    pub fn session_reasoning_matches(session: &serde_json::Value, requested: Option<&str>) -> bool {
        let variant = &session["model"]["variant"];
        match requested {
            None | Some("default") => variant.is_null() || variant == "default",
            Some(id) => variant == id,
        }
    }

    pub async fn session(&self, id: &str) -> Result<Option<serde_json::Value>> {
        safe_id(id)?;
        Ok(self
            .request(Method::GET, &format!("/api/session/{id}"), None)
            .await?
            .map(|v| v["data"].clone()))
    }

    pub async fn delete_session(&self, id: &str) -> Result<()> {
        safe_id(id)?;
        self.request(Method::DELETE, &format!("/api/session/{id}"), None)
            .await?;
        ensure!(
            self.session(id).await?.is_none(),
            "OpenCode session removal not confirmed"
        );
        Ok(())
    }

    /// Delete only an idle Factory-owned session at the expected location.
    /// Missing sessions make a lost delete receipt safe to retry.
    pub async fn delete_idle_factory_session(
        &self,
        id: &str,
        owner: &str,
        matches_location: impl FnOnce(&serde_json::Value) -> bool,
    ) -> Result<()> {
        let Some(session) = self.session(id).await? else {
            return Ok(());
        };
        ensure!(
            matches_factory_session(&session, id, owner) && matches_location(&session),
            "OpenCode-Session entspricht nicht der registrierten Ausführung"
        );
        ensure!(!self.active(id).await?, "OpenCode-Session ist noch aktiv");
        for kind in ["inbox", "form", "permission"] {
            ensure!(
                self.session_items(id, kind)
                    .await?
                    .as_array()
                    .is_some_and(|items| items.is_empty()),
                "OpenCode-Session hat noch offene Eingaben"
            );
        }
        self.ensure_no_session_children(id).await?;
        self.delete_session(id).await
    }

    /// Session deletion cascades to children. Refuse rather than erase an unscoped fork.
    pub async fn ensure_no_session_children(&self, id: &str) -> Result<()> {
        safe_id(id)?;
        let response = self
            .request(
                Method::GET,
                &format!("/api/session?parentID={id}&limit=1"),
                None,
            )
            .await?
            .context("OpenCode child-session query unavailable")?;
        ensure!(response["data"].as_array().is_some_and(|children| children.is_empty())
            && response["cursor"]["next"].is_null(),
            "Die Session hat verknüpfte Kind-Sessions. Diese zuerst unabhängig sichern und ihre Löschung ausdrücklich freigeben.");
        Ok(())
    }

    pub async fn session_children(
        &self,
        id: &str,
        cursor: Option<&str>,
    ) -> Result<(Vec<serde_json::Value>, Option<String>)> {
        safe_id(id)?;
        self.session_page(Some(id), cursor).await
    }

    async fn session_page(
        &self,
        parent: Option<&str>,
        cursor: Option<&str>,
    ) -> Result<(Vec<serde_json::Value>, Option<String>)> {
        let mut query = self
            .client
            .get(format!(
                "{}/api/session",
                self.registration.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .query(&[("limit", "16")]);
        if let Some(id) = parent {
            query = query.query(&[("parentID", id)]);
        }
        if let Some(cursor) = cursor {
            query = query.query(&[("cursor", cursor)]);
        }
        let response = query.send().await?.error_for_status()?;
        let value: serde_json::Value = response.json().await?;
        let children = value["data"]
            .as_array()
            .context("Session page missing")?
            .clone();
        ensure!(
            children.len() <= 16
                && parent.is_none_or(|id| children.iter().all(|c| c["parentID"] == id)),
            "Unexpected session page"
        );
        let next = match value["cursor"].get("next") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(next))
                if next.len() <= 4096 && Some(next.as_str()) != cursor =>
            {
                Some(next.clone())
            }
            _ => anyhow::bail!("Invalid session cursor"),
        };
        Ok((children, next))
    }

    /// Resolve all pages before moving sessions: a move can change the sort
    /// order. Include archived sessions and children of this private service.
    pub async fn relocate_sessions(
        &self,
        destination: impl Fn(&str) -> Option<String>,
    ) -> Result<()> {
        let mut moves = Vec::new();
        let mut cursor = None;
        loop {
            let (page, next) = self.session_page(None, cursor.as_deref()).await?;
            for session in page {
                let Some(old) = session["location"]["directory"].as_str() else {
                    continue;
                };
                if let Some(path) = destination(old) {
                    let id = session["id"]
                        .as_str()
                        .context("Missing OpenCode session ID")?;
                    safe_id(id)?;
                    moves.push((id.to_owned(), path));
                }
            }
            cursor = next;
            if cursor.is_none() {
                break;
            }
        }
        for (id, path) in moves {
            self.request(
                Method::POST,
                &format!("/api/session/{id}/move"),
                Some(serde_json::json!({"directory":path})),
            )
            .await?
            .context("OpenCode session move unavailable")?;
        }
        Ok(())
    }

    /// Open the original terminal client on an existing, location-checked session.
    /// Credentials are inherited through the child environment, never command-line arguments.
    pub async fn terminal_command(
        &self,
        id: &str,
        directory: &Path,
    ) -> Result<std::process::Command> {
        self.require_supported_service().await?;
        let session = self.session(id).await?.context(
            "Session existiert in diesem OpenCode-Service nicht; keine neue Session angelegt",
        )?;
        ensure!(
            session["id"].as_str() == Some(id),
            "OpenCode returned a different session"
        );
        let actual = session["location"]["directory"]
            .as_str()
            .context("Session location missing")?;
        ensure!(
            fs::canonicalize(actual)? == fs::canonicalize(directory)?,
            "Session und Arbeitsordner stimmen nicht ueberein"
        );
        let mut command = std::process::Command::new("opencode");
        command
            .args(["--server", self.registration.url.as_str(), "--session", id])
            .arg(directory)
            .current_dir(directory)
            .env("OPENCODE_PASSWORD", &self.registration.password)
            .env_remove("FACTORY_TOKEN")
            .env_remove("FACTORY_TOKEN_FILE");
        Ok(command)
    }

    pub async fn create_session(
        &self,
        id: &str,
        directory: &str,
        command: &str,
        provider: &str,
        model: &str,
        permissions: Option<serde_json::Value>,
        direct: bool,
    ) -> Result<()> {
        self.create_session_as(
            id,
            directory,
            command,
            provider,
            model,
            permissions,
            direct,
            "build",
        )
        .await
    }

    pub(super) async fn create_session_as(
        &self,
        id: &str,
        directory: &str,
        command: &str,
        provider: &str,
        model: &str,
        permissions: Option<serde_json::Value>,
        direct: bool,
        agent: &str,
    ) -> Result<()> {
        safe_id(id)?;
        let mut metadata = serde_json::json!({"factory_command":command});
        if direct {
            metadata["factory_direct"] = serde_json::Value::Bool(true);
        }
        let result = self
            .request(
                Method::POST,
                "/api/session",
                Some(serde_json::json!({
                    "id":id,"agent":agent,
                    "location":{"directory":directory},"model":{"providerID":provider,"id":model},
                    "metadata":metadata,
                    "permissions": permissions
                })),
            )
            .await?;
        ensure!(
            result
                .as_ref()
                .and_then(|v| v.pointer("/data/id"))
                .and_then(|v| v.as_str())
                == Some(id),
            "Session creation not confirmed"
        );
        Ok(())
    }

    pub async fn repo_skill_paths(&self, directory: &str) -> Result<serde_json::Value> {
        self.location_get("/api/skill", directory).await
    }

    /// Reconcile rules without rewriting an already matching session.
    pub async fn ensure_session_permissions(
        &self,
        id: &str,
        permissions: &serde_json::Value,
    ) -> Result<()> {
        safe_id(id)?;
        if self.session(id).await?.as_ref().is_some_and(|session| {
            session["id"] == id && session.get("permissions") == Some(permissions)
        }) {
            return Ok(());
        }
        self.set_session_permissions(id, permissions).await
    }

    /// Explicit updates must be acknowledged even if existing rules match.
    pub async fn set_session_permissions(
        &self,
        id: &str,
        permissions: &serde_json::Value,
    ) -> Result<()> {
        safe_id(id)?;
        // Native V2 session.update acknowledges with 204 No Content. Confirm
        // the persisted rules with a separate read, not a nonexistent PATCH body.
        self.request(
            Method::PATCH,
            &format!("/api/session/{id}"),
            Some(serde_json::json!({"permissions":permissions})),
        )
        .await?
        .context("OpenCode session missing while updating permissions")?;
        let updated = self.session(id).await?;
        ensure!(
            updated
                .as_ref()
                .is_some_and(|session| session["id"] == id
                    && session.get("permissions") == Some(permissions)),
            "OpenCode did not confirm the session permissions"
        );
        Ok(())
    }

    pub async fn set_session_model(&self, id: &str, provider: &str, model: &str) -> Result<()> {
        self.set_session_model_variant(id, provider, model, None)
            .await
    }

    pub async fn set_session_model_variant(
        &self,
        id: &str,
        provider: &str,
        model: &str,
        variant: Option<&str>,
    ) -> Result<()> {
        safe_id(id)?;
        let mut selected = serde_json::json!({"providerID":provider,"id":model});
        if let Some(variant) = variant {
            selected["variant"] = variant.into();
        }
        self.request(
            Method::POST,
            &format!("/api/session/{id}/model"),
            Some(serde_json::json!({"model":selected})),
        )
        .await?
        .context("OpenCode session missing while updating model")?;
        let updated = self.session(id).await?;
        ensure!(
            updated.is_some_and(|session| session["id"] == id
                && session["model"]["providerID"] == provider
                && session["model"]["id"] == model
                && Self::session_reasoning_matches(&session, variant)),
            "OpenCode did not confirm the session model and reasoning"
        );
        Ok(())
    }

    pub async fn local_mcp_statuses(
        &self,
        directory: &str,
    ) -> Result<std::collections::BTreeMap<String, String>> {
        let data = self.location_get("/api/mcp", directory).await?;
        data.as_array()
            .context("MCP status list missing")?
            .iter()
            .map(|entry| {
                Ok((
                    entry["name"]
                        .as_str()
                        .context("MCP name missing")?
                        .to_owned(),
                    entry["status"]["status"]
                        .as_str()
                        .context("MCP status missing")?
                        .to_owned(),
                ))
            })
            .collect()
    }

    pub async fn connect_local_mcp(
        &self,
        directory: &str,
        name: &str,
        command: &[String],
    ) -> Result<()> {
        self.connect_mcp(
            directory,
            name,
            serde_json::json!({"type":"local","command":command,
            "codemode":false,"pool":false}),
            Duration::from_secs(5),
        )
        .await
    }

    pub async fn connect_remote_mcp(
        &self,
        directory: &str,
        name: &str,
        url: &str,
        token: &str,
    ) -> Result<()> {
        self.connect_mcp(
            directory,
            name,
            serde_json::json!({"type":"remote","url":url,
            "headers":{"Authorization":format!("Bearer {token}")},"oauth":false,
            "codemode":false,"pool":false}),
            Duration::from_secs(8),
        )
        .await
    }

    pub async fn remove_local_mcp_probe(&self, directory: &str) {
        self.remove_runtime_mcp(directory, "yf-local-probe").await;
    }

    pub async fn remove_runtime_mcp(&self, directory: &str, name: &str) {
        if name != "yf-local-probe"
            && !(name.starts_with("yfr-")
                && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'))
        {
            return;
        }
        let _ = self
            .client
            .delete(format!(
                "{}/api/experimental/mcp/{name}",
                self.registration.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .query(&[("location[directory]", directory)])
            .timeout(std::time::Duration::from_secs(4))
            .send()
            .await;
    }

    pub(super) async fn connect_mcp(
        &self,
        directory: &str,
        name: &str,
        mut config: serde_json::Value,
        phase: Duration,
    ) -> Result<()> {
        ensure!(
            !name.is_empty() && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'),
            "Invalid MCP name"
        );
        // The PUT may cover both the transport handshake and tool discovery.
        // The short timeout for ordinary session reads must not cancel it.
        // OpenCode otherwise waits up to 12 hours for a single tool result.
        // Let it report the timeout on the original call and resume the agent.
        config["timeout"] = serde_json::json!({
            "startup": phase.as_millis(),
            "catalog": phase.as_millis(),
            "execution": Duration::from_secs(300).as_millis(),
        });
        let response = self
            .client
            .put(format!(
                "{}/api/experimental/mcp/{name}",
                self.registration.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .query(&[("location[directory]", directory)])
            .timeout(phase * 2 + Duration::from_secs(3))
            .json(&serde_json::json!({"config":config}))
            .send()
            .await
            .map_err(|error| error.without_url())
            .with_context(|| format!("OpenCode MCP-Registrierung für {name} nicht erreichbar"))?;
        if response.status() != StatusCode::NO_CONTENT {
            return Err(McpRegistrationRejected(response.status()).into());
        }
        Ok(())
    }

    /// Archive without deleting history. Repeating this update is a native no-op.
    pub async fn archive_session(&self, session: &str) -> Result<()> {
        self.set_session_archived(session, true).await
    }

    pub async fn set_session_archived(&self, session: &str, archived: bool) -> Result<()> {
        safe_id(session)?;
        let updated = self
            .request(
                Method::PATCH,
                &format!("/api/session/{session}"),
                Some(serde_json::json!({"archived": archived})),
            )
            .await?;
        ensure!(
            updated.is_some(),
            "OpenCode session disappeared while changing archive state"
        );
        Ok(())
    }
}
