#[test]
fn stateless_question_metadata_bounds_unicode_without_changing_originals() {
    let original="🔧".repeat(321);
    let preview=metadata_preview(&original,320);
    assert_eq!(preview.chars().count(),320);
    assert!(preview.ends_with('…'));
    assert_eq!(metadata_preview("short",320),"short");
    assert_eq!(original.chars().count(),321);
}
