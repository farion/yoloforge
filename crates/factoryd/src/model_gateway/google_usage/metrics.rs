use super::*;

fn millis(value: &Value) -> Option<u64> {
    chrono::DateTime::parse_from_rfc3339(value.as_str()?)
        .ok()?
        .timestamp_millis()
        .try_into()
        .ok()
}

fn number(value: &Value) -> Option<f64> {
    value["int64Value"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .or_else(|| value["int64Value"].as_f64())
        .or_else(|| value["doubleValue"].as_f64())
        .filter(|n| n.is_finite() && *n >= 0.0)
}

fn latest(series: &Value) -> Option<(&Value, u64)> {
    series["points"]
        .as_array()?
        .iter()
        .filter_map(|p| Some((p, millis(&p["interval"]["endTime"])?)))
        .max_by_key(|(_, time)| *time)
}

fn dimensions(series: &Value) -> Option<BTreeMap<String, String>> {
    if series["resource"]["type"] != format!("{SERVICE}/Location") {
        return None;
    }
    let mut result = BTreeMap::new();
    for (key, value) in series["resource"]["labels"].as_object()? {
        result.insert(format!("resource.{key}"), value.as_str()?.to_owned());
    }
    for (key, value) in series["metric"]["labels"].as_object()? {
        if key == "method" {
            continue;
        }
        result.insert(key.clone(), value.as_str()?.to_owned());
    }
    result.get("model").filter(|model| !model.is_empty())?;
    result.get("limit_name").filter(|name| !name.is_empty())?;
    Some(result)
}

fn duration(series: &Value) -> Option<u64> {
    let name = series["metric"]["labels"]["limit_name"]
        .as_str()?
        .to_ascii_lowercase();
    if name.contains("perminute") {
        Some(60)
    } else if name.contains("perday") {
        Some(86400)
    } else {
        None
    }
}

pub(super) fn day_start(seconds: u64) -> Option<u64> {
    let date = chrono::DateTime::from_timestamp(i64::try_from(seconds).ok()?, 0)?
        .with_timezone(&chrono_tz::America::Los_Angeles);
    use chrono::TimeZone;
    chrono_tz::America::Los_Angeles
        .from_local_datetime(&date.date_naive().and_hms_opt(0, 0, 0)?)
        .single()?
        .timestamp()
        .try_into()
        .ok()
}

pub(super) fn parse_series(limits: &[Value], usage: &[Value], now: u64) -> ProviderUsage {
    let mut windows = Vec::new();
    for limit in limits {
        let kind = limit["metric"]["type"].as_str().unwrap_or_default();
        let Some(metric) = kind
            .strip_prefix(PREFIX)
            .and_then(|s| s.strip_suffix("/limit"))
        else {
            continue;
        };
        if !QUOTAS.contains(&metric) || limit["metricKind"] != "GAUGE" {
            continue;
        }
        let Some(key) = dimensions(limit) else {
            continue;
        };
        let Some(seconds) = duration(limit) else {
            continue;
        };
        let Some((point, _)) = latest(limit).filter(|(_, t)| *t <= now && now - *t <= 360_000)
        else {
            continue;
        };
        let Some(capacity) = number(&point["value"]) else {
            continue;
        };
        let mut matched = Vec::new();
        for used in usage {
            if used["metric"]["type"] != format!("{PREFIX}{metric}/usage")
                || used["metricKind"] != "DELTA"
                || dimensions(used).as_ref() != Some(&key)
            {
                continue;
            }
            let Some((p, t)) = latest(used)
                .filter(|(_, t)| *t <= now && (seconds == 86400 || now - *t <= 360_000))
            else {
                continue;
            };
            let value = if seconds == 60 {
                if millis(&p["interval"]["startTime"])
                    .is_none_or(|start| t.saturating_sub(start) != 60_000)
                {
                    continue;
                }
                number(&p["value"])
            } else {
                let Some(start) = day_start(now / 1000).map(|s| s * 1000) else {
                    continue;
                };
                if t <= start {
                    continue;
                }
                let mut sum = 0.0;
                let mut valid = true;
                for p in used["points"].as_array().into_iter().flatten() {
                    let Some(end) = millis(&p["interval"]["endTime"]) else {
                        valid = false;
                        break;
                    };
                    if end <= start {
                        continue;
                    }
                    if end > now || millis(&p["interval"]["startTime"]).is_none_or(|s| s < start) {
                        valid = false;
                        break;
                    }
                    if let Some(n) = number(&p["value"]) {
                        sum += n;
                    } else {
                        valid = false;
                        break;
                    }
                }
                valid.then_some(sum)
            };
            if let Some(value) = value {
                matched.push((t, value));
            }
        }
        let Some(newest) = matched.iter().map(|(t, _)| *t).max() else {
            continue;
        };
        // Different methods are additive only for the same reporting interval.
        if matched.iter().any(|(t, _)| *t != newest) {
            continue;
        }
        let used: f64 = matched.into_iter().map(|(_, n)| n).sum();
        if !used.is_finite() {
            continue;
        }
        let label = format!("{} · {} · {}", key["model"], metric, key["limit_name"]);
        windows.push(UsageWindow {
            scope: Some(label),
            duration_seconds: seconds,
            remaining_percent: if capacity == 0.0 {
                0.0
            } else {
                (100.0 - used / capacity * 100.0).clamp(0.0, 100.0)
            },
            // Monitoring is delayed, not a live countdown to a future quota reset.
            resets_unix_ms: None,
        });
    }
    windows.sort_by(|a, b| a.remaining_percent.total_cmp(&b.remaining_percent));
    windows.truncate(16);
    ProviderUsage {
        provider_id: "google".into(),
        issue: windows
            .is_empty()
            .then_some(UsageIssue::CloudMetricsUnavailable),
        windows,
        checked_unix_ms: Some(now),
        ..Default::default()
    }
}
