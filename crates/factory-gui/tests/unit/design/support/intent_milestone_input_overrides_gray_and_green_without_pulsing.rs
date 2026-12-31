#[cfg(test)]
#[test]
fn intent_milestone_input_overrides_gray_and_green_without_pulsing() {
    use crate::app::{GREEN, PURPLE};
    use factory_core::TicketState::*;
    let gray = Color32::from_gray(128);
    for (state, colors) in [
        (DispatchBlocked, [PURPLE, gray, gray, gray, gray]),
        (ImplementationNeedsReply, [GREEN, PURPLE, gray, gray, gray]),
        (ValidationNeedsReply, [GREEN, GREEN, PURPLE, gray, gray]),
        (MergerExhausted, [GREEN, GREEN, GREEN, PURPLE, gray]),
        (WaitingAcceptance, [GREEN, GREEN, GREEN, GREEN, PURPLE]),
        (TargetMainConfirmed, [GREEN, GREEN, GREEN, GREEN, PURPLE]),
        (Accepted, [GREEN; 5]),
        (ImplementationWaitingRunner, [GREEN, gray, gray, gray, gray]),
        (ValidationQueued, [GREEN, GREEN, gray, gray, gray]),
    ] {
        let milestones = IntentMilestones::new(state, false);
        assert_eq!(
            std::array::from_fn(|i| milestones.color(i, 0.35)),
            colors,
            "{state:?}"
        );
        assert_eq!(
            milestones
                .summary()
                .matches(crate::tr!("Nutzeraktion erforderlich"))
                .count(),
            usize::from(colors.contains(&PURPLE)),
            "{state:?}"
        );
    }
    assert!(IntentMilestones::new(WaitingAcceptance, false)
        .summary()
        .contains(crate::tr!("Nicht nötig")));
}
