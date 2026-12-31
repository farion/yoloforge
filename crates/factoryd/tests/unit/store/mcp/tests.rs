use super::*;

fn fixture_program() -> String {
    std::env::current_exe()
        .unwrap()
        .into_os_string()
        .into_string()
        .unwrap()
}

#[test]
fn catalog_defaults_to_all_runners_and_persists_explicit_exclusions() {
    let store = Store::open_test(Path::new(":memory:")).unwrap();
    let first = RunnerId::new();
    let future = RunnerId::new();
    let old = serde_json::json!({
        "revision": 0,
        "entries": [{"id":"test","name":"Test","command":[fixture_program()],"runners":[first]}]
    });
    let mut val = old.clone();
    val["entries"][0]["all_runners"] = serde_json::json!(true);
    let legacy_upgraded: LocalMcpCatalog = serde_json::from_value(val).unwrap();
    {
        let mut db = store.0.get().unwrap();
        let tx = db.transaction().unwrap();
        super::super::catalog_storage::save_local_mcp_catalog(&tx, &legacy_upgraded).unwrap();
        tx.commit().unwrap();
    }
    let mut catalog = store.local_mcp_catalog().unwrap();
    assert!(catalog.entries[0].enabled_on(first));
    assert!(catalog.entries[0].enabled_on(future));
    catalog.entries[0].excluded_runners = vec![first, first];
    store
        .save_local_mcp_catalog(SetLocalMcpCatalog {
            request_id: RequestId::new(),
            catalog,
        })
        .unwrap();
    let restored = store.local_mcp_catalog().unwrap();
    assert_eq!(restored.entries[0].excluded_runners, vec![first]);
    assert!(!restored.entries[0].enabled_on(first));
    assert!(restored.entries[0].enabled_on(future));
    assert!(restored.entries[0].enabled_on(RunnerId::new()));
    // Old immutable execution profiles keep their original allowlist.
    let pinned: LocalMcp = serde_json::from_value(old["entries"][0].clone()).unwrap();
    assert!(pinned.enabled_on(first));
    assert!(!pinned.enabled_on(future));
}
