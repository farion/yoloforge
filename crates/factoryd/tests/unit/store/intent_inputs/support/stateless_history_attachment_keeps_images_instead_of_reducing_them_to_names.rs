#[test]
fn stateless_history_attachment_keeps_images_instead_of_reducing_them_to_names() {
    let mut input: Input = serde_json::from_value(
        serde_json::json!({"sequence":1,"request_id":RequestId::new(),
        "command_id":null,"accepted_unix_ms":1,"delivered_unix_ms":null,"processed_unix_ms":null,
        "prompt":"More candidates","attachments":[]}),
    )
    .unwrap();
    history_attachment(
        &mut input,
        "image",
        "clipboard.png".into(),
        "image/png".into(),
        Some(b"image".to_vec()),
    )
    .unwrap();
    history_attachment(
        &mut input,
        "file",
        "notes.txt".into(),
        "text/plain".into(),
        None,
    )
    .unwrap();
    assert_eq!(
        input.images,
        vec![PromptImage {
            name: "clipboard.png".into(),
            mime: "image/png".into(),
            data: "aW1hZ2U=".into()
        }]
    );
    assert_eq!(input.attachments, vec!["notes.txt"]);
    assert!(history_attachment(
        &mut input,
        "image",
        "broken.png".into(),
        "image/png".into(),
        None
    )
    .is_err());
}
