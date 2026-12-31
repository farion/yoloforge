//! Provider-reported account quotas, never estimates from local token counts.
use serde::{Deserialize, Serialize};

pub const REFRESH_SECONDS: u64 = 5 * 60;
pub const MAX_AGE_MS: u64 = (REFRESH_SECONDS + 60) * 1000;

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
    /// Failed refreshes carry their issue, not a replacement for the last sample.
    /// Call only for the same access/account binding.
    pub fn retain_last_sample(&mut self, previous: &Self) {
        if self.issue == Some(UsageIssue::RequestFailed) {
            self.plan.clone_from(&previous.plan);
            self.windows.clone_from(&previous.windows);
            self.checked_unix_ms = previous.checked_unix_ms;
        }
    }

    /// Bounds runner telemetry before retaining it in the transient registry.
    pub fn valid(&self) -> bool {
        self.windows.len() <= 16
            && self.plan.as_ref().is_none_or(|plan| plan.len() <= 120)
            && [&self.access_id, &self.name, &self.provider_id]
                .iter()
                .all(|text| text.len() <= 200)
            && self.windows.iter().all(|window| {
                window.duration_seconds > 0
                    && window.remaining_percent.is_finite()
                    && (0.0..=100.0).contains(&window.remaining_percent)
                    && window.scope.as_ref().is_none_or(|scope| scope.len() <= 120)
            })
    }

    pub fn fresh(&self, now: u64) -> bool {
        self.checked_unix_ms.is_some_and(|checked| {
            checked <= now.saturating_add(5_000) && now.saturating_sub(checked) < MAX_AGE_MS
        })
    }

    pub fn remaining_percent(&self, now: u64) -> Option<f64> {
        if self
            .issue
            .is_some_and(|issue| issue != UsageIssue::RequestFailed)
        {
            return None;
        }
        let windows = self
            .windows
            .iter()
            .filter(|window| self.display_window(window))
            .collect::<Vec<_>>();
        if windows
            .iter()
            .any(|window| window.resets_unix_ms.is_some_and(|reset| reset <= now))
        {
            return None;
        }
        windows
            .into_iter()
            .filter_map(|window| {
                window
                    .remaining_percent
                    .is_finite()
                    .then_some(window.remaining_percent.clamp(0.0, 100.0))
            })
            .reduce(f64::min)
    }

    /// Reset of the account-wide window driving the displayed percentage.
    pub fn resets_unix_ms(&self, now: u64) -> Option<u64> {
        self.binding_window(now)?.resets_unix_ms
    }

    /// Remaining time fraction, decreasing on the same scale as the quota bar.
    pub fn remaining_time_fraction(&self, now: u64) -> Option<f64> {
        let window = self.binding_window(now)?;
        let reset = window.resets_unix_ms?;
        if window.duration_seconds == 0 {
            return None;
        }
        Some(
            (reset.saturating_sub(now) as f64 / (window.duration_seconds as f64 * 1000.0))
                .clamp(0.0, 1.0),
        )
    }

    fn binding_window(&self, now: u64) -> Option<&UsageWindow> {
        let remaining = self.remaining_percent(now)?;
        self.windows.iter().find(|window| {
            self.display_window(window)
                && window.remaining_percent.is_finite()
                && window.remaining_percent.clamp(0.0, 100.0) == remaining
        })
    }

    // Google Cloud quotas are per project/model, never an account-wide pool.
    // The bar shows the tightest reported scope; details retain its identity.
    fn display_window(&self, window: &UsageWindow) -> bool {
        window.scope.is_none() || self.provider_id == "google"
    }
}

#[cfg(test)]
#[path = "../tests/unit/provider_usage/tests.rs"]
mod tests;
