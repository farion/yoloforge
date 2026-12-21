//! Read-only, bounded remote Runner diagnostics.
use factory_core::{RequestId, RunnerId};
use serde::{Deserialize, Serialize};

pub const CAPABILITY: &str = "runner-diagnostics-v1";
pub const MAX_BYTES: usize = 32768;
pub const MAX_LINES: usize = 500;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub runner: Option<RunnerId>,
    pub cursor: Option<String>,
    pub since_ms: Option<u64>,
    pub until_ms: Option<u64>,
    pub lines: Option<usize>,
}

impl Query {
    pub fn valid(&self) -> bool {
        self.lines.is_none_or(|n| n > 0 && n <= MAX_LINES)
            && self.cursor.as_ref().is_none_or(|s| s.len() <= 80)
            && !matches!((self.since_ms, self.until_ms), (Some(a), Some(b)) if a > b)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub id: RequestId,
    pub query: Query,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Line {
    pub at_ms: u64,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Page {
    Ok { lines: Vec<Line>, next_cursor: String, has_more: bool },
    Error { code: String },
}

impl Page {
    pub fn error(code: &str) -> Self { Self::Error { code: code.into() } }
    pub fn bounded(&self) -> bool {
        serde_json::to_vec(self).is_ok_and(|v| v.len() <= MAX_BYTES)
            && match self {
                Self::Ok { lines, next_cursor, .. } => lines.len() <= MAX_LINES && next_cursor.len() <= 80,
                Self::Error { code } => ["invalid_query", "invalid_cursor", "runner_restarted", "process_restarted", "cursor_expired"].contains(&code.as_str()),
            }
    }
}

/// Conservative masking: never return a fragment of a credential-bearing message.
pub fn redact(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let sensitive = ["authorization", "bearer ", "password", "passwd", "secret", "token",
        "api_key", "apikey", "api-key", "private key", "credential", "cookie", "://"];
    if sensitive.iter().any(|key| lower.contains(key))
        || text.split(|c: char| !c.is_ascii_alphanumeric() && !"_-/+=.".contains(c))
            .any(|word| word.len() >= 32
                && !(word.len() == 36 && word.as_bytes()[8] == b'-'
                    && word.parse::<RequestId>().is_ok()))
        || text.contains("-----BEGIN") || text.contains("-----END")
    { "[REDACTED: credential-bearing diagnostic]".into() } else { text.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query_limits_and_masking() {
        assert!(Query::default().valid());
        assert!(!Query { lines: Some(501), ..Query::default() }.valid());
        assert!(!Query { since_ms: Some(2), until_ms: Some(1), ..Query::default() }.valid());
        for secret in ["Authorization: Bearer abc", "password=x", "https://user:pass@host",
            "api_key=abc", "ghp_012345678901234567890123456789012345", "-----BEGIN PRIVATE KEY-----",
            "0123456789abcdef0123456789abcdef", "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz+/=="] {
            assert!(redact(secret).starts_with("[REDACTED"));
        }
        assert_eq!(redact("Runner connection refused"), "Runner connection refused");
        let id = RequestId::new().to_string();
        assert_eq!(redact(&format!("Command {id} failed")), format!("Command {id} failed"));
        assert!(!Page::error("password=secret").bounded());
    }
}
