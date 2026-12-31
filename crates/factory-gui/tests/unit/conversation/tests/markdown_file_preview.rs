#[test]
fn markdown_file_preview_formats_only_markdown_documents() {
    for (target, markdown) in [
        ("assets/README.MD#section", true),
        ("guide.markdown", true),
        ("note.txt", false),
    ] {
        let mut app = crate::tests::fixture();
        let ctx = app.backend.context().clone();
        let result = super::FilePreviewResult::default();
        let mut content = "# Vergleich\n\n**Startwert**\n\n| Ansicht | Bild |\n|---|---|\n| Sonne | [A](detail.jpg) |".to_owned();
        if target == "guide.markdown" {
            content.push_str(&"\n".repeat(super::MAX_MARKDOWN_BYTES));
        }
        *result.lock().unwrap() = Some(Ok(factory_protocol::file_preview::Preview::Text {
            content,
        }));
        ctx.data_mut(|data| {
            data.insert_temp(
                egui::Id::new("opencode-file-preview"),
                super::FilePreviewDialog {
                    target: target.into(),
                    command: CommandId::new(),
                    request: RequestId::new(),
                    generation: app.backend.generation,
                    result,
                },
            )
        });
        let mut text = vec![];
        for _ in 0..3 {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                super::show_file_preview(ctx, &mut app)
            });
            for shape in output.shapes {
                crate::tests::shape_text(&shape.shape, &mut text);
            }
        }
        let visible = text.join(" ");
        assert!(
            visible.contains("Vergleich") && visible.contains("Sonne"),
            "{visible}"
        );
        for marker in ["# Vergleich", "**Startwert**", "detail.jpg", "|---|"] {
            assert_eq!(visible.contains(marker), !markdown, "{visible}");
        }
    }
}

#[test]
fn markdown_file_preview_resolves_links_from_document_directory() {
    use super::attachments::preview_link;
    for (base, link, expected) in [
        ("assets/d/README.md", "A+B.jpg", "assets/d/A+B.jpg"),
        (
            "assets/d/README.md",
            "../../docs/test.md#abc",
            "docs/test.md#abc",
        ),
        ("C:\\repo\\README.md", "test.md", "C:/repo/test.md"),
        ("/repo/docs/a.md", "../test.md", "/repo/test.md"),
        ("file:///repo/a.md", "test.md", "file:///repo/test.md"),
    ] {
        assert_eq!(preview_link(base, link).as_deref(), Some(expected));
    }
    assert_eq!(preview_link("README.md", "../outside"), None);
}
