use super::*;

#[test]
fn native_orchestrator_reply_uses_the_readable_projection_and_retains_the_archive() {
    let mut app = crate::tests::fixture();
    let command = {
        let snapshot = Arc::make_mut(app.snapshot.as_mut().unwrap());
        let spec = snapshot.commands[0].agent_spec.as_mut().unwrap();
        spec.role = "orchestrator".into();
        spec.prompt = factory_core::embedded_prompt!(
            "orchestrator/title-and-mcps.md",
            task = "\"Test\"",
            mcps = r#"{"mcp-a":"Docs","mcp-b":"OpenArt"}"#
        );
        snapshot.commands[0].id
    };
    let original =
        r#"{"intent_title":"Abwärtskompatibilität","required_mcps":["mcp-b","mcp-a","unknown"]}"#;
    let entry = ArchivedMessage {
        sequence: 1,
        sample_revision: 1,
        captured_unix_ms: 1,
        message: serde_json::json!({"type":"assistant","finish":"stop","text":original}),
    };
    let ctx = egui::Context::default();
    let output = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            crate::conversation::message(ui, &mut app, command, &entry, false);
        });
    });
    let texts = crate::tests::frame_text(&output);
    assert!(texts.contains(&format!("{}: Abwärtskompatibilität", crate::tr!("Titel"))));
    assert!(texts.contains(&format!(
        "{}: OpenArt, Docs, unknown",
        crate::tr!("Benötigte MCPs")
    )));
    assert_eq!(entry.message["text"], original);
}

#[test]
fn title_and_mcps_are_readable_but_literal_and_unknown_fields_stay_raw() {
    let mut app = crate::tests::fixture();
    for (mcps, expected) in [
        ("[]", crate::tr!("Keine")),
        ("[\"OpenArtAi\"]", "OpenArtAi"),
    ] {
        let original = format!(
            r#"{{"intent_title":"Abwärtskompatibilität **literal**","required_mcps":{mcps}}}"#
        );
        let ctx = egui::Context::default();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default()
                .show(ctx, |ui| assert!(render(ui, &mut app, &original, "")));
        });
        let texts = crate::tests::frame_text(&output);
        assert!(texts.contains(&format!(
            "{}: Abwärtskompatibilität **literal**",
            crate::tr!("Titel")
        )));
        assert!(texts.contains(&format!("{}: {expected}", crate::tr!("Benötigte MCPs"))));
        assert!(!texts.iter().any(|text| text.contains("intent_title")));
    }
    for raw in [
        r#"{"intent_title":"Title","required_mcps":[],"extra":true}"#,
        r#"{"intent_title":"Title","required_mcps":[3]}"#,
        r#"{"intent_title":"Title"}"#,
        r#"{"intent_title":"Title","required_mcps":[]} trailing"#,
    ] {
        assert!(
            parse(raw).is_none(),
            "keep unsupported native data visible: {raw}"
        );
    }
}
