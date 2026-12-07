use crate::{app::*, design, views};
use factory_core::TicketState;

#[test]
fn all_intent_pills_use_the_shared_six_status_palette_in_both_languages() {
    let mut used = std::collections::BTreeSet::new();
    for &state in TicketState::ALL {
        let expected = match state.pill_status() {
            "ready" => GREEN,
            "working" => BLUE,
            "technical" => PURPLE,
            "user" => AMBER,
            "error" => RED,
            "inactive" => MUTED,
            value => panic!("Invalid status {value}"),
        };
        used.insert(state.pill_status());
        assert_eq!(views::intent_pill_color(state), expected, "{}",state.code());
        for label in [state.label_de(),state.label_en()] {
            assert_eq!(views::pill_status_color(label),expected,"{label}");
        }
    }
    assert_eq!(used.len(),6);
    for (state,color) in [
        (TicketState::Ready,GREEN),(TicketState::Accepted,GREEN),
        (TicketState::InProgress,BLUE),(TicketState::WaitingRunner,PURPLE),
        (TicketState::WaitingAcceptance,AMBER),(TicketState::MergerExhausted,AMBER),
        (TicketState::ExecutionModelMissing,RED),(TicketState::Cancelled,MUTED),
    ] {
        assert_eq!(views::intent_pill_color(state),color);
    }
}

#[test]
fn every_pill_status_has_one_distinct_phosphor_icon() {
    use egui_phosphor::regular as icons;
    for (color,icon) in [(GREEN,icons::CHECK_CIRCLE),(BLUE,icons::GEAR_SIX),
        (PURPLE,icons::CLOCK),(AMBER,icons::QUESTION),(RED,icons::WARNING_CIRCLE),(MUTED,icons::MINUS)] {
        assert_eq!(design::status_icon(color),icon);
    }
}

#[test]
fn technical_pills_do_not_recolor_logs_or_native_opencode_statuses() {
    assert_eq!(views::pill_status_color(crate::tr!("In Bearbeitung")),BLUE);
    assert_eq!(views::status_color(crate::tr!("In Bearbeitung")),GREEN);
    assert_eq!(views::pill_status_color(crate::tr!("Wartet auf Runner")),PURPLE);
    assert_eq!(views::pill_status_color(crate::tr!("Runner offline")),MUTED);
    assert_eq!(views::pill_status_color(crate::tr!("Abgebrochen")),MUTED);
}
