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
    /// None denotes an account-wide window. Google project/model scopes also
    /// drive its quota bar; other providers' model-specific windows are details only.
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
    CloudConfigurationRequired,
    CloudMetricsUnavailable,
    CloudPermissionDenied,
    CloudApiDisabled,
    CloudResourceNotFound,
    CloudInvalidRequest,
    CloudBillingRequired,
}

impl ProviderUsage {
    /// Bounds runner telemetry before retaining it in the transient registry.
    pub fn valid(&self) -> bool {
        self.windows.len() <= 16 && self.plan.as_ref().is_none_or(|plan| plan.len() <= 120)
            && [&self.access_id, &self.name, &self.provider_id].iter().all(|text| text.len() <= 200)
            && self.windows.iter().all(|window| window.duration_seconds > 0
                && window.remaining_percent.is_finite()
                && (0.0..=100.0).contains(&window.remaining_percent)
                && window.scope.as_ref().is_none_or(|scope| scope.len() <= 120))
    }

    pub fn fresh(&self, now: u64) -> bool {
        self.checked_unix_ms.is_some_and(|checked|
            checked <= now.saturating_add(5_000) && now.saturating_sub(checked) < 90_000)
    }

    pub fn remaining_percent(&self, now: u64) -> Option<f64> {
        if self.issue.is_some() { return None; }
        let windows = self.windows.iter().filter(|window| self.display_window(window)).collect::<Vec<_>>();
        if windows.iter().any(|window| window.resets_unix_ms.is_some_and(|reset| reset <= now)) {
            return None;
        }
        windows.into_iter().filter_map(|window| {
            window.remaining_percent.is_finite().then_some(window.remaining_percent.clamp(0.0,100.0))
        }).reduce(f64::min)
    }

    /// Reset of the account-wide window driving the displayed percentage.
    pub fn resets_unix_ms(&self, now: u64) -> Option<u64> {
        self.binding_window(now)?.resets_unix_ms
    }

    /// Remaining time fraction, decreasing on the same scale as the quota bar.
    pub fn remaining_time_fraction(&self, now: u64) -> Option<f64> {
        let window = self.binding_window(now)?;
        let reset = window.resets_unix_ms?;
        if window.duration_seconds == 0 { return None; }
        Some((reset.saturating_sub(now) as f64
            / (window.duration_seconds as f64 * 1000.0)).clamp(0.0, 1.0))
    }

    fn binding_window(&self, now: u64) -> Option<&UsageWindow> {
        let remaining = self.remaining_percent(now)?;
        self.windows.iter().find(|window| self.display_window(window)
            && window.remaining_percent.is_finite()
            && window.remaining_percent.clamp(0.0,100.0) == remaining)
    }

    // Google Cloud quotas are per project/model, never an account-wide pool.
    // The bar shows the tightest reported scope; details retain its identity.
    fn display_window(&self, window: &UsageWindow) -> bool {
        window.scope.is_none() || self.provider_id == "google"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn google_project_model_scopes_drive_the_bar_without_changing_other_providers() {
        let mut sample=ProviderUsage {provider_id:"google".into(),windows:vec![
            UsageWindow {scope:Some("flash requests".into()),duration_seconds:60,remaining_percent:70.0,resets_unix_ms:None},
            UsageWindow {scope:Some("pro tokens".into()),duration_seconds:60,remaining_percent:0.0,resets_unix_ms:None},
        ],..Default::default()};
        assert_eq!(sample.remaining_percent(100),Some(0.0));
        assert_eq!(sample.remaining_time_fraction(100),None);
        sample.provider_id="openai".into();
        assert_eq!(sample.remaining_percent(100),None);
    }
    #[test]
    fn remaining_time_tracks_binding_window_and_requires_a_valid_reset() {
        let duration=604_800;
        let reset=duration*1000+100;
        let mut usage=ProviderUsage {windows:vec![
            UsageWindow {scope:Some("model".into()),duration_seconds:1,
                remaining_percent:0.0,resets_unix_ms:Some(reset)},
            UsageWindow {scope:None,duration_seconds:18_000,
                remaining_percent:90.0,resets_unix_ms:Some(reset)},
            UsageWindow {scope:None,duration_seconds:duration,
                remaining_percent:40.0,resets_unix_ms:Some(reset)},
        ],..Default::default()};
        assert_eq!(usage.remaining_time_fraction(0),Some(1.0));
        assert_eq!(usage.remaining_time_fraction(100),Some(1.0));
        assert_eq!(usage.remaining_time_fraction(100+duration*250),Some(0.75));
        assert_eq!(usage.remaining_time_fraction(100+duration*500),Some(0.5));
        assert_eq!(usage.remaining_time_fraction(100+duration*750),Some(0.25));
        assert!(usage.remaining_time_fraction(reset-1).unwrap()<0.001);
        assert_eq!(usage.remaining_time_fraction(reset),None);
        usage.windows[2].duration_seconds=0;
        assert_eq!(usage.remaining_time_fraction(100),None);
        usage.windows[2].duration_seconds=duration;
        usage.windows[2].resets_unix_ms=None;
        assert_eq!(usage.remaining_time_fraction(100),None);
        usage.windows[2].resets_unix_ms=Some(reset);
        usage.issue=Some(UsageIssue::RequestFailed);
        assert_eq!(usage.remaining_time_fraction(100),None);
    }
    #[test]
    fn runner_quota_rejects_stale_future_or_unbounded_telemetry() {
        let mut sample = ProviderUsage { checked_unix_ms: Some(100_000), ..Default::default() };
        assert!(sample.valid());
        assert!(sample.fresh(100_000));
        assert!(!sample.fresh(190_000));
        assert!(!sample.fresh(94_999));
        sample.windows.push(UsageWindow { scope: None, duration_seconds: 18_000,
            remaining_percent: 101.0, resets_unix_ms: None });
        assert!(!sample.valid());
        sample.windows[0].remaining_percent = 0.0;
        assert!(sample.valid());
        sample.windows = vec![sample.windows[0].clone(); 17];
        assert!(!sample.valid());
    }
    #[test]
    fn account_bar_uses_the_binding_window_not_model_specific_limits_or_expired_samples() {
        let mut usage=ProviderUsage::default();
        let window=|scope,remaining,reset|UsageWindow {scope,duration_seconds:18000,
            remaining_percent:remaining,resets_unix_ms:reset};
        assert_eq!(usage.remaining_percent(100),None);
        usage.windows=vec![window(None,65.0,Some(200)),window(None,32.0,Some(300)),
            window(Some("model".into()),0.0,None)];
        assert_eq!(usage.remaining_percent(100),Some(32.0));
        assert_eq!(usage.resets_unix_ms(100),Some(300));
        assert_eq!(usage.remaining_percent(200),None);
        assert_eq!(usage.resets_unix_ms(200),None);
        usage.issue=Some(UsageIssue::RequestFailed);
        assert_eq!(usage.remaining_percent(100),None);
        assert_eq!(usage.resets_unix_ms(100),None);
    }
}
