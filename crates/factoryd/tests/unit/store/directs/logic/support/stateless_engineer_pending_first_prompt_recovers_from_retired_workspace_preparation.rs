#[test]
fn stateless_engineer_pending_first_prompt_recovers_from_retired_workspace_preparation() {
    for (publication, expected) in [(true, NextPrompt::Wait), (false, NextPrompt::StartFollowup)] {
        assert_eq!(
            next_turn(
                CommandKind::RunAgent,
                CommandState::Succeeded,
                false,
                publication,
                true
            ),
            expected
        );
    }
    for state in [CommandState::Succeeded, CommandState::Failed] {
        for retry in [false, true] {
            assert_eq!(
                next_turn(CommandKind::PrepareWorkspace, state, retry, false, true),
                NextPrompt::StartFirst
            );
        }
    }
    for state in [CommandState::Pending, CommandState::Accepted] {
        assert_eq!(
            next_turn(CommandKind::PrepareWorkspace, state, false, false, true),
            NextPrompt::Wait
        );
    }
    assert_eq!(
        next_turn(
            CommandKind::PrepareWorkspace,
            CommandState::Failed,
            false,
            false,
            false
        ),
        NextPrompt::Wait
    );
    assert_eq!(
        next_turn(
            CommandKind::PrepareWorkspace,
            CommandState::Failed,
            true,
            false,
            false
        ),
        NextPrompt::RetryPreparation
    );
    assert_eq!(
        next_turn(
            CommandKind::RunAgent,
            CommandState::Accepted,
            false,
            false,
            true
        ),
        NextPrompt::Wait
    );
}
