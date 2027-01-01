use super::*;
use serde_json::json;

#[test]
fn v1_before_list_cli_preferences_preserves_login_drafts_and_settings_across_restart() {
    let directory = tempfile::tempdir().unwrap();
    let server = "https://factory.example";
    let credential =
        save_connection_token_in(&directory.path().join("credentials"), server, "test-secret")
            .unwrap();
    write_remembered_factory(
        directory.path(),
        &RememberedConnection::Connected(RememberedFactory {
            local: Some(false),
            server: server.into(),
            credential_file: credential.clone(),
        }),
    )
    .unwrap();
    let connection = fs::read(directory.path().join("last-factory.json")).unwrap();
    // Frozen v1 document: deliberately not serialized from today's Settings.
    let document = json!({
        "format":"yoloforge-desktop", "version":1, "data":{
            "archived_orchestrator_failures":[], "bridge_retired_delivery":null,
            "cached_projects":[], "desktop_notifications":true,
            "direct_intent_drafts":[], "executed_direct_actions":[], "form_drafts":[],
            "hide_overview_session_activity":true, "language":"german",
            "local_copies":[], "local_copy_migrations":[], "local_factory_claude_login":null,
            "merger_drafts":[], "merger_submissions":[], "offline_tasks":[],
            "page":"Tasks", "pending":[], "pending_chat_prompts":{"7":"Mein Entwurf"},
            "pending_direct_actions":{}, "project":null, "project_saves":[],
            "question_drafts":[], "session_prompts":[], "sidebar_collapsed":true,
            "task_as_draft":true, "task_drafts":[], "task_keep_open":true
        }
    });
    let path = directory.path().join("desktop.json");
    let original = serde_json::to_vec(&document).unwrap();
    fs::write(&path, &original).unwrap();
    let mut settings = format::load_settings_in(directory.path()).unwrap();
    assert!(!settings.hide_intent_session_activity);
    assert!(!settings.hide_chat_session_activity);
    assert_eq!(settings.credential_for(server), Some(&credential));
    assert_eq!(fs::read(&path).unwrap(), original);
    settings.hide_chat_session_activity = true;
    format::save_settings_in(directory.path(), &settings).unwrap();
    let restarted = format::load_settings_in(directory.path()).unwrap();
    assert!(restarted.hide_overview_session_activity);
    assert!(!restarted.hide_intent_session_activity);
    assert!(restarted.hide_chat_session_activity);
    assert!(restarted.sidebar_collapsed && restarted.task_as_draft && restarted.task_keep_open);
    assert_eq!(restarted.language, crate::i18n::Language::German);
    assert_eq!(
        restarted.pending_chat_prompts.get(&7).map(String::as_str),
        Some("Mein Entwurf")
    );
    assert_eq!(restarted.credential_for(server), Some(&credential));
    assert_eq!(
        fs::read(directory.path().join("last-factory.json")).unwrap(),
        connection
    );
}
