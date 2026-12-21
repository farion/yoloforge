//! The native execution claim fences Factory fallback while a restarted turn
//! is being reattached. This endpoint observes; it never wakes or replays work.
use super::*;

impl OpenCodeClient {
    pub async fn native_recovery_pending(&self, session: &str) -> Result<bool> {
        safe_id(session)?;
        let value = self.request(Method::GET,
            &format!("/factory-continuity?session={session}"), None).await?
            .context("Managed OpenCode continuity response missing")?;
        let claimed = value["claimed"].as_bool().context("Native execution claim missing")?;
        let active = value["active"].as_bool().context("Native execution ownership missing")?;
        Ok(claimed && !active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Json, Router};
    use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

    #[tokio::test]
    async fn native_claim_fences_fallback_without_resubmitting_any_session() {
        let state = Arc::new(AtomicUsize::new(0));
        let observed = state.clone();
        let app = Router::new().route("/factory-continuity", get(move || {
            let state = observed.load(Ordering::SeqCst);
            async move { Json(match state {
                0 => serde_json::json!({"claimed":true,"active":false}),
                1 => serde_json::json!({"claimed":true,"active":true}),
                2 => serde_json::json!({"claimed":false,"active":false}),
                _ => serde_json::json!({}),
            }) }
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = OpenCodeClient::with_credentials(format!("http://{}", listener.local_addr().unwrap()),
            "fixture".into(), Duration::from_secs(2)).unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        for session in ["ses_chat", "ses_reviewer", "ses_orchestrator", "ses_worker"] {
            state.store(0, Ordering::SeqCst);
            assert!(client.native_recovery_pending(session).await.unwrap());
            for terminal in [1, 2] {
                state.store(terminal, Ordering::SeqCst);
                assert!(!client.native_recovery_pending(session).await.unwrap());
            }
            state.store(3, Ordering::SeqCst);
            assert!(client.native_recovery_pending(session).await.is_err(), "Missing facts never authorize fallback");
        }
        server.abort();
        assert!(client.native_recovery_pending("ses_chat").await.is_err());
    }
}
