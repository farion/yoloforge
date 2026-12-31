#[test]
fn stateless_direct_queue_only_admits_after_the_current_turn() {
    use CommandKind::*;
    use CommandState::*;
    use NextPrompt::*;
    for kind in [PrepareWorkspace, RunAgent] {
        for state in [Pending, Accepted] {
            assert_eq!(next_prompt(kind, state, true, false), Wait);
        }
    }
    assert_eq!(
        next_prompt(PrepareWorkspace, Succeeded, true, false),
        StartFirst
    );
    assert_eq!(next_prompt(PrepareWorkspace, Failed, false, false), Wait);
    assert_eq!(
        next_prompt(PrepareWorkspace, Failed, true, false),
        RetryPreparation
    );
    assert_eq!(next_prompt(RunAgent, Succeeded, false, true), Wait);
    assert_eq!(
        next_prompt(RunAgent, Succeeded, false, false),
        StartFollowup
    );
    assert_eq!(next_prompt(RunAgent, Failed, false, false), StartFollowup);
}
