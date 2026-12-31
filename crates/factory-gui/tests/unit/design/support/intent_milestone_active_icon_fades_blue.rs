#[cfg(test)]
#[test]
fn intent_milestone_active_icon_fades_blue() {
    use crate::app::{BLUE, GREEN};
    use factory_core::TicketState::*;
    for (state, merging) in [
        (InProgress, false),
        (Validating, false),
        (IntegrationQueued, true),
        (TargetMainPending, false),
    ] {
        let milestones = IntentMilestones::new(state, merging);
        assert!(milestones.working, "{state:?}");
        for pulse in [0.35, 0.675, 1.0] {
            for index in 0..5 {
                let expected = if index < milestones.completed {
                    GREEN
                } else if index == milestones.completed {
                    BLUE.gamma_multiply(pulse)
                } else {
                    Color32::from_gray(128)
                };
                assert_eq!(
                    milestones.color(index, pulse),
                    expected,
                    "{state:?}, {index}, {pulse}"
                );
            }
        }
    }
}
