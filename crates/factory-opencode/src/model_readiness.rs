use super::*;

impl OpenCodeClient {
    /// A local, user-facing entry into OpenCode's provider and MCP sign-in UI.
    pub async fn project_terminal_command(
        &self,
        directory: &Path,
    ) -> Result<std::process::Command> {
        self.require_supported_service().await?;
        let directory = fs::canonicalize(directory)?;
        ensure!(directory.is_dir(), "Projektarbeitsordner fehlt");
        let mut command = std::process::Command::new("opencode");
        command
            .args(["--server", self.registration.url.as_str()])
            .arg(&directory)
            .current_dir(directory)
            .env("OPENCODE_PASSWORD", &self.registration.password)
            .env_remove("FACTORY_TOKEN")
            .env_remove("FACTORY_TOKEN_FILE");
        Ok(command)
    }

    /// Read-only status, deliberately not a paid model probe or credential export.
    pub async fn readiness(&self, directory: &str, provider: &str, model: &str) -> Result<String> {
        self.require_supported_service().await?;
        let mut lines = vec!["OpenCode-V2-Service erreichbar".to_string()];
        if provider.is_empty() || model.is_empty() {
            lines.push("Projektmodell fehlt: Provider-ID und Modell-ID explizit konfigurieren. Kein automatisches Ersatzmodell.".into());
        } else {
            lines.push(format!("Projektmodell: {provider}/{model}"));
        }
        for (path, label) in [("/api/integration", "Anmeldungen"), ("/api/mcp", "MCP")] {
            let value = self.location_get(path, directory).await?;
            let items = value
                .as_array()
                .context("Invalid OpenCode status response")?;
            if items.is_empty() {
                lines.push(format!("{label}: keine Eintraege"));
            }
            for item in items {
                if path == "/api/mcp" {
                    let name = item["name"].as_str().unwrap_or("?");
                    let status = item["status"]["status"].as_str().unwrap_or("unknown");
                    lines.push(format!(
                        "MCP {name}: {status}{}",
                        if status == "needs_auth" {
                            " — in OpenCode /mcps anmelden"
                        } else {
                            ""
                        }
                    ));
                } else {
                    let name = item["name"].as_str().unwrap_or("?");
                    let count = item["connections"].as_array().map_or(0, Vec::len);
                    if count == 0 && !item["id"].as_str().is_some_and(|id| id == provider) {
                        continue;
                    }
                    let needs_auth = item["connections"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|c| c["status"]["status"] == "needs_auth"));
                    lines.push(format!(
                        "Anmeldung {name}: {}",
                        if needs_auth {
                            "Anmeldung abgelaufen oder erforderlich — OpenCode oeffnen"
                        } else if count == 0 {
                            "keine Verbindung hinterlegt"
                        } else {
                            "Verbindung hinterlegt (kein Modellaufruf getestet)"
                        }
                    ));
                }
            }
        }
        lines.push("\nOAuth/Provider und MCP-Anmeldung: Projektliste → o → OpenCode-Anmeldedialoge.\nStatus erneut mit r pruefen. Hinterlegte Verbindungen beweisen keine gueltigen Tokens oder Modellverfuegbarkeit.".into());
        Ok(lines
            .join("\n")
            .chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .collect())
    }

    pub(super) async fn location_get(
        &self,
        path: &str,
        directory: &str,
    ) -> Result<serde_json::Value> {
        let response = self
            .client
            .get(format!(
                "{}{}",
                self.registration.url.trim_end_matches('/'),
                path
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .query(&[("location[directory]", directory)])
            .send()
            .await
            .map_err(|_| anyhow::anyhow!("OpenCode-Verbindung nicht verfuegbar"))?;
        ensure!(
            response.status().is_success(),
            "OpenCode-Status HTTP {}",
            response.status().as_u16()
        );
        let value: serde_json::Value = response
            .json()
            .await
            .context("Invalid OpenCode status response")?;
        ensure!(
            value["location"]["directory"] == directory,
            "OpenCode-Status gehoert zu anderem Projektordner"
        );
        Ok(value["data"].clone())
    }

    pub async fn claude_agent_models(&self, directory: Option<&str>) -> Result<Vec<String>> {
        claude_agent_model_ids(&self.claude_agent_catalog_value(directory).await?)
    }

    pub async fn claude_agent_catalog(
        &self,
        directory: Option<&str>,
    ) -> Result<std::collections::BTreeMap<String, factory_protocol::models::ModelDetails>> {
        factory_protocol::models::native_model_details(
            &self.claude_agent_catalog_value(directory).await?,
            "claude-agent",
        )
        .context("Invalid OpenCode model catalog")
    }

    async fn claude_agent_catalog_value(
        &self,
        directory: Option<&str>,
    ) -> Result<serde_json::Value> {
        let response = self
            .client
            .get(format!(
                "{}/api/model",
                self.registration.url.trim_end_matches('/')
            ))
            .query(&directory.map(|directory| [("location[directory]", directory)]))
            .basic_auth("opencode", Some(&self.registration.password))
            .timeout(std::time::Duration::from_secs(3))
            .send()
            .await?
            .error_for_status()?;
        Ok(response.json().await?)
    }

    /// Whether OpenCode already holds a Claude Agent credential; credentials are not per directory.
    pub async fn claude_agent_connected(&self, directory: &str) -> Result<bool> {
        claude_agent_has_connection(&self.integrations(directory).await?)
    }

    /// OpenCode's reason why the linked Claude Code login cannot be used, if any.
    pub async fn claude_agent_login_problem(&self, directory: &str) -> Result<Option<String>> {
        claude_agent_login_problem(&self.integrations(directory).await?)
    }

    pub(super) async fn integrations(&self, directory: &str) -> Result<serde_json::Value> {
        let response = self
            .client
            .get(format!(
                "{}/api/integration",
                self.registration.url.trim_end_matches('/')
            ))
            .query(&[("location[directory]", directory)])
            .basic_auth("opencode", Some(&self.registration.password))
            .timeout(std::time::Duration::from_secs(3))
            .send()
            .await?
            .error_for_status()?;
        Ok(response.json().await?)
    }

    /// Connects Claude Agent for this project directory to the Claude Code login on this machine.
    pub async fn connect_claude_agent(&self, directory: &str) -> Result<()> {
        self.client
            .post(format!(
                "{}/api/integration/claude-agent/connect/external",
                self.registration.url.trim_end_matches('/')
            ))
            .query(&[("location[directory]", directory)])
            .basic_auth("opencode", Some(&self.registration.password))
            .json(&serde_json::json!({"methodID": "claude-login"}))
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await?
            .error_for_status()
            .context("OpenCode konnte Claude Agent nicht verbinden")?;
        Ok(())
    }

    pub async fn default_model(&self, directory: &str) -> Result<(String, String)> {
        let response = self
            .client
            .get(format!(
                "{}/api/model/default",
                self.registration.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.registration.password))
            .query(&[("location[directory]", directory)])
            .send()
            .await?;
        ensure!(
            response.status().is_success(),
            "OpenCode default model unavailable"
        );
        let value: serde_json::Value = response.json().await?;
        ensure!(
            value["location"]["directory"] == directory,
            "Default model belongs to another location"
        );
        let model = &value["data"];
        let provider = model["providerID"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("No default provider; OpenCode sign-in required")?;
        let id = model["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("No default model; OpenCode sign-in required")?;
        Ok((provider.into(), id.into()))
    }
}
