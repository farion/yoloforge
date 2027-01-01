use super::*;
use serde_json::json;

#[test]
fn clipboard_support_preserves_fixed_older_drafts_login_and_preferences() {
    let directory = tempfile::tempdir().unwrap();
    let profile = RememberedFactory {
        local: Some(false),
        server: "https://factory.example".into(),
        credential_file: directory.path().join("remote.token"),
    };
    write_remembered_factory(
        directory.path(),
        &RememberedConnection::Connected(profile.clone()),
    )
    .unwrap();
    let connection = fs::read(directory.path().join("last-factory.json")).unwrap();
    let settings = format::load_settings_in(directory.path()).unwrap();
    format::save_settings_in(directory.path(), &settings).unwrap();
    let path = directory.path().join("desktop.json");
    let mut old: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    // Frozen pre-clipboard draft structure, independent of today's serializers.
    let draft = json!({
        "server":profile.server, "project":ProjectId::new(), "ticket":null,
        "revision":7, "prompt":"Keep my image", "images":[
            {"name":"old.png","mime":"image/png","data":"AA=="}
        ], "files":[], "requested_session":null, "requested_runner":null,
        "include_project_knowledge":true, "grill_me":true,
        "implementer":null, "local_mcps":null, "model_loaded":false,
        "base":null, "queue_resolution":null, "edit_token":null
    });
    old["data"]["task_drafts"] = json!([draft.clone()]);
    old["data"]["session_prompts"] = json!([{"id":RequestId::new(),"draft":draft.clone()}]);
    old["data"]["direct_intent_drafts"] = json!([]);
    old["data"]["offline_tasks"] = json!([{
        "id":RequestId::new(), "draft":draft, "project_name":"Project",
        "edit":null,"sync_request":null,"sync_error":null
    }]);
    old["data"]["question_drafts"] = json!([{
        "server":profile.server,"question":QuestionId::new(),"values":{},
        "custom_answers":{},"decision":"","images":[
            {"name":"question.png","mime":"image/png","data":"AA=="}
        ]
    }]);
    old["data"]["language"] = json!("german");
    old["data"]["task_keep_open"] = json!(true);
    fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
    let mut loaded = format::load_settings_in(directory.path()).unwrap();
    assert_eq!(
        loaded.credential_for(&profile.server),
        Some(&profile.credential_file)
    );
    assert!(loaded.task_drafts[0].clipboard_images.is_empty());
    assert!(loaded.question_drafts[0].clipboard_images.is_empty());
    assert!(loaded.session_prompts[0].draft.clipboard_images.is_empty());
    assert!(loaded.offline_tasks[0].draft.clipboard_images.is_empty());
    assert_eq!(loaded.task_drafts[0].images[0].data, "AA==");
    assert!(loaded.task_keep_open);
    assert_eq!(loaded.language, crate::i18n::Language::German);
    let original =
        PromptImage::from_bytes("original.png".into(), b"\x89PNG\r\n\x1a\noriginal").unwrap();
    let jpeg = PromptImage::from_bytes("compressed.jpg".into(), b"\xff\xd8\xffjpeg").unwrap();
    loaded.task_drafts[0].add_clipboard_image(jpeg.clone(), original.clone());
    format::save_settings_in(directory.path(), &loaded).unwrap();
    let mut restarted = format::load_settings_in(directory.path()).unwrap();
    assert!(restarted.task_drafts[0].select_clipboard_original(1, true));
    assert_eq!(restarted.task_drafts[0].images[1], original);
    assert!(restarted.task_drafts[0].select_clipboard_original(1, false));
    assert_eq!(restarted.task_drafts[0].images[1], jpeg);
    assert_eq!(restarted.session_prompts[0].draft.prompt, "Keep my image");
    assert_eq!(restarted.offline_tasks[0].draft.images[0].name, "old.png");
    assert_eq!(restarted.question_drafts[0].images[0].name, "question.png");
    assert!(restarted.task_keep_open);
    assert_eq!(
        restarted.credential_for(&profile.server),
        Some(&profile.credential_file)
    );
    assert_eq!(
        fs::read(directory.path().join("last-factory.json")).unwrap(),
        connection
    );
}
