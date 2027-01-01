use super::*;
use factory_core::statistics::StatisticRow;

#[test]
fn rows_use_only_requested_prepared_metrics_in_display_order() {
    let rows = rows();
    assert_eq!(
        rows.iter()
            .map(|row| (row.section, row.metric))
            .collect::<Vec<_>>(),
        vec![
            ("tokens", "total"),
            ("tokens", "input"),
            ("tokens", "output"),
            ("tokens", "cache_read"),
            ("time", ""),
            ("time", "llm_sum_ms"),
            ("time", "tool_sum_ms"),
            ("time", "user_wait_ms"),
            ("time", "infrastructure_wait_ms"),
            ("files", ""),
            ("files", "net_added"),
            ("files", "net_removed"),
            ("tools", "calls"),
            ("tools", "succeeded"),
            ("tools", "failed"),
            ("workflow", ""),
            ("workflow", "implementation_rounds"),
            ("workflow", "review_steps"),
            ("workflow", ""),
            ("workflow", "user_prompts"),
            ("workflow", "factory_prompts"),
        ]
    );
    assert_eq!(rows.iter().filter(|row| row.heading).count(), 6);
}

#[test]
fn formats_missing_zero_large_numbers_and_durations() {
    for (language, separator) in [
        (crate::i18n::Language::German, "."),
        (crate::i18n::Language::English, ","),
    ] {
        crate::i18n::set_language(language);
        assert_eq!(format_value(None, false, ""), "–");
        assert_eq!(format_value(Some("0"), false, ""), "0");
        assert_eq!(format_value(Some("0"), true, ""), "00:00:00");
        assert_eq!(format_value(Some("999"), true, ""), "00:00:00");
        assert_eq!(format_value(Some("360000000"), true, ""), "100:00:00");
        assert_eq!(
            format_value(Some("18446744073709551616"), false, ""),
            ["18", "446", "744", "073", "709", "551", "616"].join(separator)
        );
        assert_eq!(
            format_value(Some("1234"), false, "−"),
            format!("−1{separator}234")
        );
        assert_eq!(format_value(Some("invalid"), false, "+"), "–");
    }
}

#[test]
fn totals_never_add_overlapping_durations_or_group_dimensions() {
    let statistics = Statistics {
        rows: vec![
            StatisticRow {
                section: "time".into(),
                metric: "active_elapsed_ms".into(),
                dimension: "".into(),
                value: Some("10000".into()),
            },
            StatisticRow {
                section: "time".into(),
                metric: "user_wait_ms".into(),
                dimension: "".into(),
                value: Some("10000".into()),
            },
            StatisticRow {
                section: "tokens".into(),
                metric: "input".into(),
                dimension: "group".into(),
                value: Some("100".into()),
            },
        ],
        ..Default::default()
    };
    let rows = rows();
    assert_eq!(value(&statistics, &rows[4]), "–");
    assert_eq!(value(&statistics, &rows[1]), "–");
    assert_eq!(value(&statistics, &rows[9]), "");
}
