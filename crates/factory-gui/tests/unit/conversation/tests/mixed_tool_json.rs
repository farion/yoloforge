#[test]
fn generic_tool_json_with_trailing_text_is_split_without_losing_native_content() {
    use super::*;
    for raw in [
        r#"{"status":"PENDING","historyId":"abc","pollAfterSeconds":5}"#,
        r#"[{"nested":{"text":"literal } [ and \"quotes\" 😀"}}]"#,
    ] {
        for suffix in [
            "\nGeneration submitted. Call openart_creation_wait.",
            " trailing text",
            "\r\nKeep native text 😀\r\n{\"not\":\"another inferred block\"}\r\n",
        ] {
            let captured = format!("{raw}{suffix}");
            let sections = tools::tool_output_sections(&captured, true);
            assert_eq!(
                sections,
                vec![
                    (pretty_json_text(raw).unwrap(), true),
                    (suffix.into(), false)
                ]
            );
            assert_eq!(
                serde_json::from_str::<Value>(&sections[0].0).unwrap(),
                serde_json::from_str::<Value>(raw).unwrap()
            );
            assert_eq!(
                tools::tool_output_sections(&captured, false),
                vec![(captured, false)]
            );
        }
    }
    for raw in [
        "plain text",
        r#"{"unfinished":"#,
        "42 trailing",
        "text before {\"ok\":true}",
    ] {
        assert_eq!(
            tools::tool_output_sections(raw, true),
            vec![(raw.into(), false)]
        );
    }
}

#[test]
fn generic_tool_mixed_output_renders_highlighted_json_and_plain_suffix() {
    use super::*;
    let raw = r#"{"status":"PENDING","pollAfterSeconds":5}"#;
    let suffix = "\nGeneration submitted. Keep all trailing text 😀.";
    let captured = format!("{raw}{suffix}");
    for output in [
        json!(&captured),
        json!([
            {"type":"text","text":raw}, {"type":"text","text":&suffix[1..]}
        ]),
    ] {
        let part =
            json!({"name":"openart_generate_image","state":{"status":"completed","output":output}});
        let original = part.clone();
        let ctx = egui::Context::default();
        let frame = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                transcript_style(ui);
                tool_row(ui, &part);
            });
        });
        let expected = pretty_json_text(raw).unwrap();
        let json = frame
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == expected => Some(text),
                _ => None,
            })
            .expect("JSON prefix is indented independently of the trailing text");
        let colors: std::collections::BTreeSet<_> = json
            .galley
            .job
            .sections
            .iter()
            .map(|section| section.format.color.to_array())
            .collect();
        assert!(colors.len() >= 3);
        let text = crate::tests::frame_text(&frame);
        assert!(
            text.iter().any(|text| text.contains(&suffix[1..])),
            "{text:?}"
        );
        assert_eq!(part, original);
        assert_eq!(tool_output(&part), captured);
    }
}
