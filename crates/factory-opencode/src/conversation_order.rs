use super::OpenCodeClient;
use anyhow::{ensure, Context, Result};
use std::collections::BTreeMap;

impl OpenCodeClient {
    /// Validate the complete source contract before anything reaches the outbox.
    /// Missing keys are a concrete runtime-version/protocol error, not repair work.
    pub(super) fn attach_positions(
        &self,
        page: &serde_json::Value,
        messages: &mut [serde_json::Value],
    ) -> Result<()> {
        let positions: BTreeMap<String, u64> = serde_json::from_value(
            page.get("positions")
                .context("OpenCode archive source positions missing; update the managed runtime")?
                .clone(),
        )?;
        ensure!(
            positions.len() == messages.len() && positions.values().all(|p| *p < (1 << 31) - 1),
            "Invalid archive source positions"
        );
        let ids = messages
            .iter()
            .filter_map(|message| message["id"].as_str())
            .collect::<std::collections::BTreeSet<_>>();
        let distinct_positions = positions
            .values()
            .collect::<std::collections::BTreeSet<_>>();
        ensure!(
            ids.len() == messages.len()
                && distinct_positions.len() == messages.len()
                && positions.keys().all(|id| ids.contains(id.as_str())),
            "Duplicate or foreign archive source positions"
        );
        for message in messages.iter() {
            let id = message["id"]
                .as_str()
                .context("Native message ID missing")?;
            ensure!(
                positions.contains_key(id),
                "Native message position missing"
            );
        }
        for message in messages {
            let id = message["id"]
                .as_str()
                .context("Native message ID missing")?;
            let position = positions
                .get(id)
                .context("Native message position missing")?;
            factory_core::conversation_order::wrap(message, *position);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/unit/conversation_order/tests.rs"]
mod tests;
