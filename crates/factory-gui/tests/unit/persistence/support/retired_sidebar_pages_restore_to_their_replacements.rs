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
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .remove("bridge_retired_delivery");
        value["page"] = serde_json::json!(legacy);
        let settings = bridge::settings(value).unwrap();
        assert_eq!(settings.page, page);
    }
}
