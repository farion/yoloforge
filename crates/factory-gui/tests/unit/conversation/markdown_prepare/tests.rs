use super::*;

#[test]
fn xml_envelopes_stay_whole_and_fenced_examples_are_not_reparsed() {
    let xml = "<mcp_instructions><server name=\"mcp\">\n    Credit **budget**\n\n    [file](a.png)\n</server>\n</mcp_instructions>";
    let shell = "<background-result kind=\"shell\" command=\"echo \">\"\">\n_a_ *b*\nExit code: 1\n</background-result>";
    let source = format!("Before\n{xml}\n**After**\n{shell}\nDone");
    let ranges = literal_ranges(&source);
    assert_eq!(
        ranges
            .iter()
            .map(|r| &source[r.clone()])
            .collect::<Vec<_>>(),
        vec![xml, shell]
    );
    assert!(literal_ranges(&format!("```xml\n{xml}\n```")).is_empty());
    let partial = "<background-result kind=\"shell\">\npartial";
    assert_eq!(literal_ranges(partial), vec![0..partial.len()]);
    assert!(literal_ranges("Use <server> inline").is_empty());
}

#[test]
fn preparation_reuses_source_but_keeps_streamed_revisions_and_eviction_correct() {
    let ctx = egui::Context::default();
    let source = "# Result\n\n[local](file:///work/a.rs) ![image](https://example.test/a.png)\n\n\
        | A | B |\n| --- | --- |\n| one | two |\n\n```rust\nfn main() {}\n```\n";
    let mut first = None;
    for _ in 0..8 {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let prepared = get(ctx, source);
            assert!(is_prompt(ctx, source));
            assert!(prepared.safe.contains("\\![image]"));
            assert_eq!(prepared.blocks.len(), 2);
            assert!(prepared
                .prose
                .iter()
                .any(|prose| prose.links.contains("file:///work/a.rs")));
            if let Some(first) = &first {
                assert!(Arc::ptr_eq(first, &prepared));
            }
            first = Some(prepared);
        });
    }
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        let updated = get(ctx, &format!("{source}streamed text"));
        assert!(!Arc::ptr_eq(first.as_ref().unwrap(), &updated));
        assert!(updated.safe.ends_with("streamed text"));
    });
    let retired = Arc::downgrade(first.as_ref().unwrap());
    drop(first);
    for _ in 0..3 {
        let _ = ctx.run(egui::RawInput::default(), |_| {});
    }
    assert!(retired.upgrade().is_none());
}
