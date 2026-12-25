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
    assert!(sample.fresh(100_000 + REFRESH_SECONDS * 1000));
    assert!(sample.fresh(100_000 + MAX_AGE_MS - 1));
    assert!(!sample.fresh(100_000 + MAX_AGE_MS));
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
