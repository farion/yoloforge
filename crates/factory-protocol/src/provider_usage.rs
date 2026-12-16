//! Provider-reported account quotas, never estimates from local token counts.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProviderUsage {
    pub access_id: String,
    pub name: String,
    pub provider_id: String,
    pub plan: Option<String>,
    pub windows: Vec<UsageWindow>,
    pub checked_unix_ms: Option<u64>,
    pub issue: Option<UsageIssue>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UsageWindow {
    /// None denotes an account-wide window; model-specific limits are tooltip-only.
    pub scope: Option<String>,
    pub duration_seconds: u64,
    pub remaining_percent: f64,
    pub resets_unix_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UsageIssue {
    NotReported,
    AuthenticationRequired,
    RequestFailed,
}

impl ProviderUsage {
    pub fn remaining_percent(&self, now: u64) -> Option<f64> {
        if self.issue.is_some() { return None; }
        let windows = self.windows.iter().filter(|window| window.scope.is_none()).collect::<Vec<_>>();
        if windows.iter().any(|window| window.resets_unix_ms.is_some_and(|reset| reset <= now)) {
            return None;
        }
        windows.into_iter().filter_map(|window| {
            window.remaining_percent.is_finite().then_some(window.remaining_percent.clamp(0.0,100.0))
        }).reduce(f64::min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn account_bar_uses_the_binding_window_not_model_specific_limits_or_expired_samples() {
        let mut usage=ProviderUsage::default();
        let window=|scope,remaining,reset|UsageWindow {scope,duration_seconds:18000,
            remaining_percent:remaining,resets_unix_ms:reset};
        assert_eq!(usage.remaining_percent(100),None);
        usage.windows=vec![window(None,65.0,Some(200)),window(None,32.0,Some(300)),
            window(Some("model".into()),0.0,None)];
        assert_eq!(usage.remaining_percent(100),Some(32.0));
        assert_eq!(usage.remaining_percent(200),None);
        usage.issue=Some(UsageIssue::RequestFailed);
        assert_eq!(usage.remaining_percent(100),None);
    }
}
