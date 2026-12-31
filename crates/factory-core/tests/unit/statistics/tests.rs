use super::*;
use serde_json::json;
#[test]
fn statistics_line_counts_match_an_independent_lcs_even_with_repeated_and_absent_lines() {
    let mut texts = vec![String::new()];
    for length in 1..=4 {
        for mut n in 0..3usize.pow(length) {
            let mut text = String::new();
            for _ in 0..length {
                text.push_str(["a\n", "b\n", "c\n"][n % 3]);
                n /= 3;
            }
            texts.push(text);
        }
    }
    for a in &texts {
        for b in &texts {
            let x = a.lines().collect::<Vec<_>>();
            let y = b.lines().collect::<Vec<_>>();
            let mut dp = vec![vec![0usize; y.len() + 1]; x.len() + 1];
            for i in 0..x.len() {
                for j in 0..y.len() {
                    dp[i + 1][j + 1] = if x[i] == y[j] {
                        dp[i][j] + 1
                    } else {
                        dp[i][j + 1].max(dp[i + 1][j])
                    };
                }
            }
            let common = dp[x.len()][y.len()];
            assert_eq!(
                text_delta(a.as_bytes(), b.as_bytes()),
                ((y.len() - common) as u64, (x.len() - common) as u64)
            );
        }
    }
    assert_eq!(
        text_delta(
            "old\n".repeat(20_000).as_bytes(),
            "new\n".repeat(20_000).as_bytes()
        ),
        (20_000, 20_000)
    );
}
#[test]
fn normalized_provider_tokens_are_summed_once() {
    for provider in ["openai", "anthropic", "google", "custom"] {
        let observed = observe_message(
            &json!({"type":"assistant","model":{"providerID":provider,"id":"m"},
            "tokens":{"input":10,"output":20,"reasoning":3,"cache":{"read":40,"write":5}}}),
            "work",
            None,
        );
        assert_eq!(
            observed.counts[&("tokens".into(), "total".into(), "".into())],
            78
        );
    }
}
#[test]
fn overlapping_intervals_have_distinct_elapsed_and_sum() {
    assert_eq!(
        interval_times([(0, 10), (5, 15), (15, 20), (30, 40)]),
        (30, 35)
    );
    assert_eq!(interval_times([(9, 1)]), (0, 0));
}
#[test]
fn preexisting_user_content_is_the_baseline_and_reverts_keep_volume() {
    let mut ledger = FileLedger::default();
    ledger.record("src/a.rs", b"user change\n", b"user change\nagent\n");
    assert_eq!(
        ledger.net()["rs"],
        FileTotals {
            added: 1,
            removed: 0,
            files: 1
        }
    );
    ledger.record("src/a.rs", b"user change\nagent\n", b"user change\n");
    assert!(ledger.net().is_empty());
    assert_eq!(
        ledger.volume["rs"],
        FileTotals {
            added: 1,
            removed: 1,
            files: 1
        }
    );
}
#[test]
fn deterministic_names_and_binary_files() {
    assert_eq!(file_type("C:\\src\\Dockerfile", false), "dockerfile");
    assert_eq!(file_type("foo.RS", false), "rs");
    assert_eq!(file_type(".env", false), "extensionless");
    assert_eq!(file_type("README", false), "extensionless");
    let mut ledger = FileLedger::default();
    ledger.record("image.png", b"\0old", b"\0new");
    assert_eq!(
        ledger.net()["binary"],
        FileTotals {
            added: 0,
            removed: 0,
            files: 1
        }
    );
}
#[test]
fn full_file_metadata_is_relative_and_never_uses_snippet_inputs() {
    let message = json!({"content":[{"type":"tool","id":"edit","name":"edit","time":{"completed":20},
        "state":{"status":"completed","input":{"oldString":"not a full file","newString":"not a full file"},
        "metadata":{"filediff":{"file":"/checkout/src/a.rs","before":"user\n","after":"user\nagent\n"}}}}]});
    let files = file_observations(&message, Some("/checkout"));
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "src/a.rs");
    assert_eq!(files[0].delta(), (1, 0));
    assert_eq!(
        file_observations(
            &json!({"content":[{"type":"tool","id":"x",
        "state":{"status":"completed","input":{"oldString":"old","newString":"new"}}}]}),
            None
        ),
        vec![]
    );
}
#[test]
fn native_file_delta_metadata_records_volume_without_inventing_a_baseline() {
    let files = file_observations(
        &json!({"content":[{"type":"tool","id":"patch","name":"patch",
        "time":{"completed":20},"state":{"status":"completed","metadata":{"files":[
            {"file":"src/lib.rs","patch":"@@ -10,1 +10,2 @@\n-old\n+new\n+line","additions":2,"deletions":1}
        ]}}}]}),
        None,
    );
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].delta(), (2, 1));
    assert!(!files[0].complete);
    assert_eq!(FILE_TYPES_VERSION, 1);
}
#[test]
fn missing_measurements_and_tool_outcomes_are_not_invented() {
    let o = observe_message(
        &json!({"type":"assistant","content":[
            {"id":"a","type":"tool","name":"shell","state":{"status":"error","time":{"start":1,"end":5}}},
            {"id":"b","type":"tool","name":"read","state":{"status":"cancelled"}},
            {"id":"c","type":"tool","name":"patch","state":{"status":"running"}}
        ]}),
        "review",
        None,
    );
    assert!(!o
        .counts
        .contains_key(&("tokens".into(), "total".into(), "".into())));
    assert_eq!(o.counts[&("tools".into(), "calls".into(), "".into())], 2);
    assert_eq!(o.counts[&("tools".into(), "failed".into(), "".into())], 1);
    assert!(!o
        .counts
        .contains_key(&("tools".into(), "retries".into(), "".into())));
    assert_eq!(
        o.counts[&("time".into(), "tool_sum_ms".into(), "".into())],
        4
    );
}
#[test]
fn activity_replay_and_restart_preserve_closed_intervals() {
    let mut cursor = ActivityCursor::default();
    assert_eq!(cursor.advance(1, 10, Some("active")), None);
    assert_eq!(cursor.advance(2, 15, Some("active")), None);
    let mut cursor: ActivityCursor =
        serde_json::from_str(&serde_json::to_string(&cursor).unwrap()).unwrap();
    assert_eq!(cursor.advance(2, 15, Some("user_wait")), None);
    assert_eq!(cursor.kind.as_deref(), Some("active"));
    assert_eq!(
        cursor.advance(3, 20, Some("user_wait")),
        Some(Interval {
            kind: "active".into(),
            start: 10,
            end: 20
        })
    );
    assert_eq!(
        cursor.advance(4, 30, None),
        Some(Interval {
            kind: "user_wait".into(),
            start: 20,
            end: 30
        })
    );
    assert_eq!(cursor.advance(3, 20, Some("active")), None);
    assert_eq!(cursor.kind, None);
}
#[test]
fn incremental_coverage_corrections_only_change_the_overlapping_range() {
    let (a, d) = adjust_coverage(&[], 0, 10, 1).unwrap();
    assert_eq!(d, 10);
    let (b, d) = adjust_coverage(&a, 5, 15, 1).unwrap();
    assert_eq!(d, 5);
    let (c, d) = adjust_coverage(&b, 0, 10, -1).unwrap();
    assert_eq!(d, -5);
    assert_eq!(
        c,
        vec![CoveredInterval {
            start: 5,
            end: 15,
            count: 1
        }]
    );
    let (d, delta) = adjust_coverage(&c, 5, 15, -1).unwrap();
    assert_eq!(delta, -10);
    assert!(d.is_empty());
    assert!(adjust_coverage(&[], 5, 15, -1).is_err());
}
#[test]
fn duplicate_samples_corrections_and_restart_have_no_additive_replay() {
    let key = ("tokens".into(), "input".into(), "".into());
    let original = BTreeMap::from([(key.clone(), "40".to_owned())]);
    assert!(metric_changes(&original, &original).is_empty());
    let correction = BTreeMap::from([(key.clone(), "7".to_owned())]);
    assert_eq!(
        metric_changes(&original, &correction),
        vec![MetricChange {
            key: key.clone(),
            before: Some("40".into()),
            after: Some("7".into())
        }]
    );
    // SQL uses the same exact decimal before/after strings and persists the
    // contribution plus its source cursor in one transaction.
    let restored: Vec<(MetricKey, String)> = serde_json::from_str(
        &serde_json::to_string(&correction.into_iter().collect::<Vec<_>>()).unwrap(),
    )
    .unwrap();
    let restored: BTreeMap<_, _> = restored.into_iter().collect();
    assert!(metric_changes(&restored, &restored).is_empty());
    let zero = BTreeMap::from([(key, "0".to_owned())]);
    assert_ne!(
        metric_changes(&restored, &zero),
        metric_changes(&restored, &BTreeMap::new())
    );
    assert!(
        accepts_source(Some((2, 9)), (2, 9)),
        "Equal-version corrections replace, not add"
    );
    assert!(
        !accepts_source(Some((3, 1)), (2, 100)),
        "Old continuation backfill cannot overwrite a newer sample"
    );
}
#[test]
fn parent_child_and_continuation_identities_count_each_native_message_once() {
    assert_eq!(
        message_source("root", None, "a"),
        message_source("root", None, "a")
    );
    assert_ne!(
        message_source("root", None, "a"),
        message_source("root", Some("child"), "a")
    );
    assert_eq!(
        message_source("another-root", Some("child"), "a"),
        message_source("root", Some("child"), "a")
    );
}
#[test]
fn workflow_rounds_do_not_count_continuations_or_replayed_original_prompts() {
    let runs = [
        observe_workflow(false, false, Some(false), false),
        observe_workflow(true, false, Some(false), false),
        observe_workflow(false, true, Some(true), false),
    ];
    let sum = |metric: &str| {
        runs.iter()
            .map(|o| o.counts[&("workflow".into(), metric.into(), "".into())])
            .sum::<u128>()
    };
    assert_eq!(sum("executions"), 3);
    assert_eq!(sum("implementation_rounds"), 1);
    assert_eq!(sum("review_steps"), 1);
    assert_eq!(sum("factory_prompts"), 1);
    assert!(runs.iter().all(|o| !o.counts.contains_key(&(
        "workflow".into(),
        "user_prompts".into(),
        "".into()
    ))));
}
#[test]
fn activity_distinguishes_agent_work_user_wait_and_infrastructure() {
    use crate::{AgentPhase as P, CommandKind as K, CommandState as S};
    assert_eq!(
        observed_activity(K::RunAgent, S::Accepted, Some(P::Running)),
        Some("active")
    );
    assert_eq!(
        observed_activity(K::RunAgent, S::Accepted, Some(P::WaitingInput)),
        Some("user_wait")
    );
    assert_eq!(
        observed_activity(K::RunAgent, S::Pending, None),
        Some("infrastructure_wait")
    );
    assert_eq!(
        observed_activity(K::RunAgent, S::Succeeded, Some(P::Running)),
        None
    );
    assert_eq!(
        observed_activity(K::RunAgent, S::Accepted, Some(P::Interrupted)),
        None
    );
}
#[test]
fn normalized_token_totals_preserve_precision_beyond_u64() {
    assert_eq!(
        token_total(&TokenUsage {
            input: u64::MAX,
            output: 1,
            ..Default::default()
        }),
        u128::from(u64::MAX) + 1
    );
}
#[test]
fn parent_child_totals_survive_replay_correction_and_serialized_restart() {
    let native = |input| {
        json!({"type":"assistant","tokens":{"input":input,"output":2,"reasoning":1,
        "cache":{"read":3,"write":0}}})
    };
    let parent = message_source("root", None, "message");
    let child = message_source("root", Some("child"), "message");
    let mut sources = BTreeMap::<String, BTreeMap<MetricKey, String>>::new();
    let mut totals = BTreeMap::<MetricKey, u128>::new();
    let mut apply = |sources: &mut BTreeMap<String, BTreeMap<MetricKey, String>>,
                     key: String,
                     value: Observation| {
        let next = value
            .counts
            .into_iter()
            .map(|(key, value)| (key, value.to_string()))
            .collect();
        let previous = sources.get(&key).cloned().unwrap_or_default();
        for change in metric_changes(&previous, &next) {
            let before = change
                .before
                .as_deref()
                .unwrap_or("0")
                .parse::<u128>()
                .unwrap();
            let after = change
                .after
                .as_deref()
                .unwrap_or("0")
                .parse::<u128>()
                .unwrap();
            let total = totals.entry(change.key).or_default();
            *total = *total - before + after;
        }
        sources.insert(key, next);
    };
    apply(
        &mut sources,
        parent.clone(),
        observe_message(&native(10), "work", None),
    );
    apply(
        &mut sources,
        child.clone(),
        observe_message(&native(20), "reviewer", None),
    );
    apply(
        &mut sources,
        parent.clone(),
        observe_message(&native(10), "work", None),
    );
    let serialized = sources
        .iter()
        .map(|(key, values)| (key, values.iter().collect::<Vec<_>>()))
        .collect::<Vec<_>>();
    let restored: Vec<(String, Vec<(MetricKey, String)>)> =
        serde_json::from_str(&serde_json::to_string(&serialized).unwrap()).unwrap();
    sources = restored
        .into_iter()
        .map(|(key, values)| (key, values.into_iter().collect()))
        .collect();
    apply(
        &mut sources,
        child,
        observe_message(&native(7), "reviewer", None),
    );
    assert_eq!(totals[&("tokens".into(), "input".into(), "".into())], 17);
    assert_eq!(totals[&("tokens".into(), "total".into(), "".into())], 29);
    assert_eq!(
        totals[&(
            "tokens".into(),
            "input".into(),
            "[\"reviewer\",\"\",\"\"]".into()
        )],
        7
    );
}
#[test]
fn tool_cancellation_is_not_inferred_from_ordinary_error_text() {
    let observed = observe_message(
        &json!({"type":"assistant","content":[
            {"id":"a","type":"tool","name":"shell","state":{"status":"error","error":{"type":"AbortError"}}},
            {"id":"b","type":"tool","name":"shell","state":{"status":"error","error":{"type":"ExitError","message":"cancel was printed"}}}
        ]}),
        "work",
        None,
    );
    assert_eq!(
        observed.counts[&("tools".into(), "cancelled".into(), "".into())],
        1
    );
    assert_eq!(
        observed.counts[&("tools".into(), "failed".into(), "".into())],
        1
    );
}
#[test]
fn invalid_native_clock_values_do_not_create_zero_duration_measurements() {
    let observed = observe_message(
        &json!({"type":"assistant","time":{"created":20,"streamed":10,"completed":u64::MAX}}),
        "work",
        None,
    );
    assert!(!observed
        .counts
        .contains_key(&("time".into(), "llm_sum_ms".into(), "".into())));
}
