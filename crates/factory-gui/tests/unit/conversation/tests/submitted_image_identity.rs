use super::*;

#[test]
fn submitted_image_identity_uses_immutable_source_and_index_not_payload() {
    let image = PromptImage {
        name: "large.png".into(),
        mime: "image/png".into(),
        data: "A".repeat(4 * 1024 * 1024),
    };
    let source = RequestId::new();
    let prompt = SubmittedPrompt::from_inputs("", std::slice::from_ref(&image), &[])
        .with_image_namespace(("input", source));
    let clone = prompt.clone();
    assert_eq!(prompt.image_key(0), clone.image_key(0));
    assert_ne!(prompt.image_key(0), prompt.image_key(1));
    let rebuilt = SubmittedPrompt::from_inputs("", std::slice::from_ref(&image), &[])
        .with_image_namespace(("input", source));
    assert_eq!(prompt.image_key(0), rebuilt.image_key(0));
    let revised = prompt.clone().with_image_namespace(("input", source, 2));
    assert_ne!(prompt.image_key(0), revised.image_key(0));
    // Key generation is independent of payload size/content, even in a render loop.
    let mut altered = prompt.clone();
    Arc::make_mut(&mut altered.images)[0].data.clear();
    assert_eq!(prompt.image_key(0), altered.image_key(0));
}

#[test]
fn attachment_only_user_prompt_never_displays_generated_instructions_as_user_text() {
    let app = crate::tests::fixture();
    let mut spec = app.snapshot.as_ref().unwrap().commands[0]
        .agent_spec
        .clone()
        .unwrap();
    spec.user_prompt = Some(String::new());
    spec.prompt = "Internal instructions, not the user's message".into();
    spec.images = vec![PromptImage {
        name: "clipboard.png".into(),
        mime: "image/png".into(),
        data: "AA==".into(),
    }];
    let prompt = SubmittedPrompt::from_agent(&spec);
    assert!(prompt.text.is_empty());
    assert_eq!(prompt.images.len(), 1);
    assert!(!is_factory_generated_prompt(
        &spec.role,
        spec.manual_turn,
        Some(true)
    ));
}
