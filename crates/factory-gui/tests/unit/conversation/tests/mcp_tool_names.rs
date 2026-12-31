#[test]
fn mcp_tool_labels_strip_only_managed_namespaces_and_keep_native_tools_unchanged() {
    for (name, expected) in [
        (
            "yfr-mcp-4a5b8248-0f8c-4b1c-86f3-13bd31d8293b-2_openart_generate_image",
            "openart_generate_image",
        ),
        (
            "yfr-other-12_openart_creation_wait",
            "openart_creation_wait",
        ),
        (
            "yf-local-server-012345abcdef_tool_with_underscores",
            "tool_with_underscores",
        ),
        ("yfr-other-2_shell", "shell"),
        ("patch", "patch"),
        ("openart_generate_image", "openart_generate_image"),
        ("other_server_tool", "other_server_tool"),
        ("yfr-server-x_tool", "yfr-server-x_tool"),
        ("yfr--2_tool", "yfr--2_tool"),
        ("yfr-server-2_", "yfr-server-2_"),
        ("yf-server-123_tool", "yf-server-123_tool"),
        ("yf-server-gggggggggggg_tool", "yf-server-gggggggggggg_tool"),
    ] {
        assert_eq!(tools::tool_display_name(name), expected, "{name}");
    }
}

#[test]
fn mcp_tool_rows_show_readable_names_but_details_retain_the_full_identity() {
    let command = CommandId::new();
    for field in ["name", "tool"] {
        for server in [
            "yfr-mcp-4a5b8248-0f8c-4b1c-86f3-13bd31d8293b-2",
            "yf-local-012345abcdef",
        ] {
            for name in ["openart_generate_image", "openart_creation_wait", "shell"] {
                let full = format!("{server}_{name}");
                let mut part = json!({"type":"tool","callId":"call","state":{
                    "status":"completed","input":{"query":"image"},"output":"complete output"}});
                part[field] = json!(full);
                let original = part.clone();
                let entry = ArchivedMessage {
                    sequence: 1,
                    sample_revision: 1,
                    captured_unix_ms: 1,
                    message: json!({"id":"m","type":"assistant","content":[part]}),
                };
                let part = archived_tool(&entry, 0).unwrap();
                let selection = ToolSelection::new(command, &entry, Some(0), part, false);
                let rows = [TranscriptRow::Message(command, Arc::new(entry.clone()))];
                assert_eq!(selection.resolve(&rows), Some(part));
                let ctx = egui::Context::default();
                let frame = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        transcript_style(ui);
                        archived_tool_row(ui, part, command, &entry, Some(0), false);
                    });
                });
                let text = crate::tests::frame_text(&frame);
                assert!(
                    text.iter().any(|text| text == &format!("{name} image")),
                    "{text:?}"
                );
                assert!(!text.iter().any(|text| text.contains(server)), "{text:?}");
                ctx.data_mut(|data| data.insert_temp(tool_dialog_id(), selection.clone()));
                // egui first measures a new modal invisibly. Its repaint must
                // produce the full, unshortened tool name on the next pass.
                let draw = || {
                    ctx.run(egui::RawInput::default(), |ctx| {
                        show_tool_dialog(ctx, &rows, true)
                    })
                };
                let sizing = draw();
                assert!(sizing.viewport_output[&egui::ViewportId::ROOT]
                    .repaint_delay
                    .is_zero());
                let frame = draw();
                let text = crate::tests::frame_text(&frame);
                assert!(text.iter().any(|text| text.contains(&full)), "{text:?}");
                assert_eq!(tool_name(part), full);
                assert_eq!(part, &original);
            }
        }
    }
}
