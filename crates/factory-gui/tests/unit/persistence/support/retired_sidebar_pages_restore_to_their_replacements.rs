#[cfg(test)]
#[test]
fn retired_sidebar_pages_restore_to_their_replacements() {
    use crate::model::Page;
    for (legacy, page) in [
        ("Orchestrator", Page::Tasks),
        ("Reviewer", Page::Tasks),
        ("Merger", Page::Tasks),
        ("Supervisor", Page::ProjectActivity),
        ("Memorizer", Page::ProjectActivity),
        ("Directs", Page::Sessions),
        ("Sessions", Page::Sessions),
        ("Releases", Page::Releases),
    ] {
        let settings: Settings = serde_json::from_value(serde_json::json!({"page": legacy})).unwrap();
        assert_eq!(settings.page, page);
    }
}
