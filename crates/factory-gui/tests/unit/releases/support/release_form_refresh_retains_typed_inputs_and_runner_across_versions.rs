#[test]
fn release_form_refresh_retains_typed_inputs_and_runner_across_versions() {
    let field = |key: &str, kind| Attribute {
        key: key.into(),
        label: key.into(),
        kind,
        required: false,
        default: None,
        options: vec![],
    };
    let definition = Definition {
        script: "a".repeat(40),
        manifest_blob: None,
        manifest: Manifest {
            runner_selection: true,
            attributes: vec![
                field("TEXT", AttributeKind::Text),
                field("NUMBER", AttributeKind::Number),
            ],
            ..Default::default()
        },
    };
    let mut draft = Draft::new(definition.clone());
    draft.input.insert("TEXT".into(), json!("keep"));
    draft.numbers.insert("NUMBER".into(), "1e".into());
    draft.runner = Some(RunnerId::new());
    let runner = draft.runner;
    let mut next = definition;
    next.script = "b".repeat(40);
    next.manifest_blob = Some("c".repeat(40));
    next.manifest
        .attributes
        .push(field("NEW", AttributeKind::Text));
    draft.refresh(next.clone());
    assert_eq!(draft.definition, next);
    assert_eq!(draft.input["TEXT"], json!("keep"));
    assert_eq!(
        draft.numbers["NUMBER"], "1e",
        "even unfinished numeric edits survive"
    );
    assert_eq!(draft.runner, runner);
    next.manifest.attributes[0].kind = AttributeKind::Checkbox;
    next.manifest.attributes.retain(|a| a.key != "NUMBER");
    draft.refresh(next);
    assert_eq!(
        draft.input["TEXT"],
        json!(false),
        "incompatible types get their new defaults"
    );
    assert!(!draft.numbers.contains_key("NUMBER"));
}
