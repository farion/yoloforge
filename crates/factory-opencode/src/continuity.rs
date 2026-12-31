//! The native execution claim fences Factory fallback while a restarted turn
//! is being reattached. This endpoint observes; it never wakes or replays work.
use super::*;

impl OpenCodeClient {
    pub async fn native_recovery_pending(&self, session: &str) -> Result<bool> {
        safe_id(session)?;
        let value = self
            .request(
                Method::GET,
                &format!("/factory-continuity?session={session}"),
                None,
            )
            .await?
            .context("Managed OpenCode continuity response missing")?;
        let claimed = value["claimed"]
            .as_bool()
            .context("Native execution claim missing")?;
        let active = value["active"]
            .as_bool()
            .context("Native execution ownership missing")?;
        Ok(claimed && !active)
    }
}

#[cfg(test)]
#[path = "../tests/unit/continuity/tests.rs"]
mod tests;
