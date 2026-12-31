//! Preserve native selectable identities (including virtual Fast models), names
//! and reasoning variants. Upstream modelID is transport metadata, not an ID.
use super::*;
use factory_protocol::models::ModelDetails;
use std::collections::BTreeMap;

pub(super) fn entries(value: &Value, provider: &str) -> Option<BTreeMap<String, ModelDetails>> {
    factory_protocol::models::native_model_details(value, provider)
}

impl Gateway {
    pub(super) async fn refresh_native_catalog(&self, store: Store) -> Result<()> {
        let inputs = store.clone();
        let (settings, bindings) = tokio::task::spawn_blocking(move || inputs.model_usage_inputs())
            .await?
            .map_err(|error| anyhow::anyhow!("Model catalog: {error:?}"))?;
        // One native snapshot for all native providers, never a UI-request probe.
        let response = self
            .0
            .client
            .get(format!(
                "{}/api/model",
                self.0.central.url.trim_end_matches('/')
            ))
            .basic_auth("opencode", Some(&self.0.central.password))
            .timeout(Duration::from_secs(15))
            .send()
            .await?
            .error_for_status()?;
        let native = key_provider::read_json(response)
            .await
            .context("Invalid native model catalog")?;
        for access in settings.accesses {
            let provider = if access.id == factory_protocol::models::OPENCODE_FREE_ACCESS
                || factory_protocol::models::KeyModelProvider::from_access_id(&access.id)
                    == Some(factory_protocol::models::KeyModelProvider::OpenCodeConsole)
            {
                "opencode"
            } else {
                let Some(provider) = factory_opencode::native_access::integration(&access.id)
                else {
                    continue;
                };
                provider
            };
            if provider != "opencode" && !bindings.contains_key(&access.id) {
                continue;
            }
            let discover = provider == "openai";
            let details = if discover || provider == "opencode" {
                entries(&native, provider).unwrap_or_default()
            } else {
                let Some(snapshot) = self
                    .native_access_snapshot(&access.id, &bindings[&access.id], &access.models)
                    .await
                else {
                    continue;
                };
                entries(&json!({"data":snapshot["models"]}), provider).unwrap_or_default()
            };
            let store = store.clone();
            tokio::task::spawn_blocking(move || {
                store.update_native_model_details(&access.id, details, discover)
            })
            .await?
            .map_err(|error| anyhow::anyhow!("Native model catalog: {error:?}"))?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/model_gateway/catalog.rs"]
mod tests;
