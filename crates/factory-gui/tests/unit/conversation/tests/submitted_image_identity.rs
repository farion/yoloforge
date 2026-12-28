use super::*;

#[test]
fn submitted_image_identity_uses_immutable_source_and_index_not_payload() {
    let image = PromptImage { name: "large.png".into(), mime: "image/png".into(), data: "A".repeat(4 * 1024 * 1024) };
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
