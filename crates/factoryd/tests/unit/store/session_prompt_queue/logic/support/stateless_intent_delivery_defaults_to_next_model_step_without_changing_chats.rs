#[test]
fn stateless_intent_delivery_defaults_to_next_model_step_without_changing_chats() {
    for delivery in [
        PromptDelivery::Queue,
        PromptDelivery::Steer,
        PromptDelivery::Interrupt,
        PromptDelivery::Cancel,
    ] {
        assert_eq!(effective_delivery(delivery, false), delivery);
        assert_eq!(
            effective_delivery(delivery, true),
            if delivery == PromptDelivery::Queue {
                PromptDelivery::Steer
            } else {
                delivery
            }
        );
    }
}
