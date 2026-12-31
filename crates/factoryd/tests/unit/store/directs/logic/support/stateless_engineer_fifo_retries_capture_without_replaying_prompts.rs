#[test]
fn stateless_engineer_fifo_retries_capture_without_replaying_prompts() {
    use factory_core::{CommandId, RequestId};
    use factory_protocol::directs::prompt_command_id;
    use std::collections::{BTreeSet, VecDeque};
    let first = prompt_command_id(RequestId::new());
    let second = prompt_command_id(RequestId::new());
    let mut queue = VecDeque::from([first, second]);
    let mut executed = BTreeSet::<CommandId>::new();
    for _ in 0..5 {
        assert_eq!(
            next_prompt(CommandKind::RunAgent, CommandState::Succeeded, false, true),
            NextPrompt::Wait
        );
        assert_eq!(queue.front(), Some(&first));
    }
    assert_eq!(
        next_prompt(CommandKind::RunAgent, CommandState::Succeeded, false, false),
        NextPrompt::StartFollowup
    );
    assert_eq!(queue.len(), 2);
    for expected in [first, second] {
        assert_eq!(
            queue.front(),
            Some(&expected),
            "Admission retries retain the request identity"
        );
        assert!(executed.insert(queue.pop_front().unwrap()));
        for state in [CommandState::Pending, CommandState::Accepted] {
            assert_eq!(
                next_prompt(CommandKind::RunAgent, state, false, false),
                NextPrompt::Wait
            );
        }
        assert_eq!(
            next_prompt(CommandKind::RunAgent, CommandState::Succeeded, false, true),
            NextPrompt::Wait
        );
        assert_eq!(
            next_prompt(CommandKind::RunAgent, CommandState::Succeeded, false, false),
            NextPrompt::StartFollowup
        );
    }
    assert!(queue.is_empty());
    assert_eq!(executed.len(), 2);
}
