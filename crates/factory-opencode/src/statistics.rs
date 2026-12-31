use super::OpenCodeClient;
use anyhow::{ensure, Result};
use factory_core::statistics_native::NativeStatisticEvent;
use serde_json::Value;

pub struct NativeStatisticsPage {
    pub events: Vec<NativeStatisticEvent>,
    pub after: u64,
    pub more: bool,
    pub observed_unix_ms: u64,
    pub active_unix_ms: u64,
}
impl NativeStatisticsPage {
    fn new(
        events: Vec<NativeStatisticEvent>,
        after: u64,
        more: bool,
        sampled: u64,
        active: bool,
    ) -> Self {
        let last = events.iter().map(|event| event.at_ms).max().unwrap_or(0);
        Self {
            events,
            after,
            more,
            observed_unix_ms: if more { last } else { sampled.max(last) },
            active_unix_ms: if !more && active { sampled } else { 0 },
        }
    }
}
impl OpenCodeClient {
    /// A bounded durable log page, never the volatile /api/event feed.
    /// Cursor advances across irrelevant events as well as statistic facts.
    pub async fn statistics_page(&self, session: &str, after: u64) -> Result<NativeStatisticsPage> {
        ensure!(
            session.starts_with("ses_")
                && session.len() > 4
                && session.len() <= 200
                && session
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')),
            "Invalid native statistics session"
        );
        let page=self.request(reqwest::Method::GET,
            &format!("/factory-statistics?session={session}&after={after}"),None).await?
            .ok_or_else(||anyhow::anyhow!(
                "Factory-OpenCode-Statistik fehlt; Runner/OpenCode auf den aktuellen Factory-Build mit OpenCode {} aktualisieren. Kein Rückgriff auf ältere Endpunkte.",
                crate::distribution::VERSION))?;
        let cursor = page["after"]
            .as_u64()
            .ok_or_else(|| anyhow::anyhow!("Native statistics cursor missing"))?;
        ensure!(cursor >= after, "Native statistics cursor moved backwards");
        let more = page["more"]
            .as_bool()
            .ok_or_else(|| anyhow::anyhow!("Native statistics page boundary missing"))?;
        ensure!(
            !more || cursor > after,
            "Native statistics source did not advance its exclusive cursor"
        );
        let values = page["events"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("Native statistics events missing"))?;
        ensure!(
            values.len() <= 64,
            "Native statistics page exceeds event limit"
        );
        let mut events = Vec::new();
        let mut previous = after;
        for value in values {
            ensure!(
                value.pointer("/data/sessionID").and_then(Value::as_str) == Some(session),
                "Foreign native statistics session"
            );
            let event = NativeStatisticEvent::from_log(value)
                .ok_or_else(|| anyhow::anyhow!("Invalid native statistics fact"))?;
            ensure!(
                event.sequence > previous && event.sequence <= cursor,
                "Native statistics event cursor mismatch"
            );
            previous = event.sequence;
            events.push(event);
        }
        ensure!(
            events.iter().map(|event| event.files.len()).sum::<usize>() <= 256,
            "Native statistics page exceeds file limit"
        );
        let sampled = page["sampled_at"].as_u64().unwrap_or(0);
        ensure!(
            sampled <= i64::MAX as u64,
            "Invalid native observation clock"
        );
        Ok(NativeStatisticsPage::new(
            events,
            cursor,
            more,
            sampled,
            page["active"].as_bool().unwrap_or(false),
        ))
    }
}

#[cfg(test)]
#[path = "../tests/unit/statistics/tests.rs"]
mod tests;
