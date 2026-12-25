#[test]
fn directs_attention_preserves_work_and_questions_independently() {
    use DirectsAttention::*;
    for (statuses, expected) in [
        (vec![], Idle),
        (vec![Idle], Idle),
        (vec![Working, Idle], Working),
        (vec![Idle, Working], Working),
        (vec![NeedsInput, Idle], NeedsInput),
        (vec![Working, NeedsInput], WorkingNeedsInput),
        (vec![NeedsInput, Working, Idle], WorkingNeedsInput),
        (vec![WorkingNeedsInput, Idle], WorkingNeedsInput),
    ] {
        assert_eq!(DirectsAttention::summarize(statuses), expected);
    }
}
