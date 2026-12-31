use super::*;

#[test]
fn stateless_terminal_history_and_policy_stop_precede_any_initial_prompt_shortcut() {
    for state in [CommandState::Succeeded, CommandState::Failed] {
        assert_eq!(
            initial_action(state, || panic!("archival only"), || panic!(), || panic!()).unwrap(),
            InitialAction::Archive
        );
    }
    for state in [CommandState::Pending, CommandState::Accepted] {
        assert_eq!(
            initial_action(
                state,
                || Ok(Some("retired".into())),
                || panic!("policy stop comes first"),
                || panic!()
            )
            .unwrap(),
            InitialAction::Stop("retired".into())
        );
        assert_eq!(
            initial_action(state, || Ok(None), || Ok(true), || Ok(false)).unwrap(),
            InitialAction::Cancelled
        );
        assert_eq!(
            initial_action(state, || Ok(None), || Ok(true), || Ok(true)).unwrap(),
            InitialAction::Resume {
                initial_cancelled: true
            }
        );
        assert_eq!(
            initial_action(
                state,
                || Ok(None),
                || Ok(false),
                || panic!("no follow-up lookup")
            )
            .unwrap(),
            InitialAction::Resume {
                initial_cancelled: false
            }
        );
    }
}
