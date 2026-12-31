use super::*;

#[test]
fn stateless_usage_accumulates_archived_values_and_distinguishes_absent_tokens() {
    let mut usage = UsageAccumulator::default();
    assert!(usage.groups.is_empty());
    assert_eq!(usage.first_observed_unix_ms, None);
    let key = ("work".into(), Some("provider".into()), Some("model".into()));
    usage
        .observe(
            key.clone(),
            true,
            Some(TokenUsage {
                input: 2400,
                output: 600,
                reasoning: 700,
                cache: CacheUsage {
                    read: 1100,
                    write: 500,
                },
            }),
            Some(200),
            Some(0.25),
        )
        .unwrap();
    usage
        .observe(key.clone(), false, None, Some(100), None)
        .unwrap();
    usage
        .observe(
            key.clone(),
            true,
            Some(TokenUsage::default()),
            Some(300),
            Some(0.0),
        )
        .unwrap();
    let group = &usage.groups[&key];
    assert_eq!((group.tokens.input, group.tokens.output), (2400, 600));
    assert_eq!(
        (
            group.tokens.reasoning,
            group.tokens.cache.read,
            group.tokens.cache.write
        ),
        (700, 1100, 500)
    );
    assert_eq!(
        (
            group.assistant_messages,
            group.messages_missing_tokens,
            group.unfinished_messages
        ),
        (3, 1, 1)
    );
    assert_eq!(
        (group.reported_cost_usd, group.messages_missing_cost),
        (0.25, 1)
    );
    assert_eq!(usage.first_observed_unix_ms, Some(200));
    let other = ("work".into(), None, None);
    usage
        .observe(
            other.clone(),
            true,
            Some(TokenUsage {
                input: u64::MAX,
                ..Default::default()
            }),
            None,
            None,
        )
        .unwrap();
    assert!(
        matches!(usage.observe(other,true,Some(TokenUsage {input:1,..Default::default()}),None,None),
        Err(StoreError::UsageEvaluation(message)) if message.contains("overflow"))
    );
}
#[test]
fn stateless_usage_token_decoding_never_turns_evaluation_errors_into_zero() {
    assert_eq!(token_counter(Some(u64::MAX.to_string())).unwrap(), u64::MAX);
    assert_eq!(token_counter(Some("0".into())).unwrap(), 0);
    for value in [
        None,
        Some("-1".into()),
        Some("1.5".into()),
        Some("18446744073709551616".into()),
    ] {
        assert!(matches!(
            token_counter(value),
            Err(StoreError::UsageEvaluation(_))
        ));
    }
    let error = database_error(pg::Error::Conversion);
    assert!(matches!(error,StoreError::UsageEvaluation(message) if message.contains("Conversion")));
}
