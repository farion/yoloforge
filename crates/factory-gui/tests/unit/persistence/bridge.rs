use super::*;
use serde_json::{json, Value};

#[test]
fn stateless_v1_before_archive_questions_restores_login_drafts_and_local_copies() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let server = "https://factory.example";
    let credential =
        save_connection_token_in(&dir.path().join("credentials"), server, "test-secret").unwrap();
    let profile = RememberedFactory {
        local: Some(false),
        server: server.into(),
        credential_file: credential.clone(),
    };
    write_remembered_factory(dir.path(), &RememberedConnection::Connected(profile)).unwrap();
    let connection = dir.path().join("last-factory.json");
    let login = fs::read(&connection).unwrap();
    let mut settings = format::load_settings_in(dir.path()).unwrap();
    settings
        .pending_chat_prompts
        .insert(42, "keep my draft".into());
    settings.local_copies.push(LocalCopy {
        server: server.into(),
        project: ProjectId::new(),
        path: r"C:\Repos\YoloForge".into(),
        import_existing: false,
    });
    format::save_settings_in(dir.path(), &settings).unwrap();
    let mut old: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let fields = old["data"].as_object_mut().unwrap();
    fields.remove("dismissed_chat_archive_questions");
    fields.remove("workspaces");
    let original = serde_json::to_vec(&old).unwrap();
    fs::write(&path, &original).unwrap();
    let mut loaded = format::load_settings_in(dir.path()).unwrap();
    assert_eq!(
        loaded.credential_for(&loaded.startup_server(String::new())),
        Some(&credential)
    );
    assert!(loaded.dismissed_chat_archive_questions.is_empty());
    assert_eq!(fs::read(&path).unwrap(), original);
    let dismissed = (server.to_owned(), CommandId::new());
    loaded
        .dismissed_chat_archive_questions
        .insert(dismissed.clone());
    format::save_settings_in(dir.path(), &loaded).unwrap();
    let restarted = format::load_settings_in(dir.path()).unwrap();
    assert!(restarted
        .dismissed_chat_archive_questions
        .contains(&dismissed));
    assert_eq!(restarted.credential_for(server), Some(&credential));
    assert_eq!(
        restarted.pending_chat_prompts,
        settings.pending_chat_prompts
    );
    assert_eq!(restarted.local_copies, settings.local_copies);
    assert_eq!(fs::read(connection).unwrap(), login);
    old["data"]["dismissed_chat_archive_questions"] = json!(false);
    fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
    assert!(format::load_settings_in(dir.path()).is_err());
    assert!(format::save_settings_in(dir.path(), &loaded).is_err());
}

fn legacy() -> Value {
    let mut value = serde_json::to_value(Settings::default()).unwrap();
    value
        .as_object_mut()
        .unwrap()
        .remove("bridge_retired_delivery");
    value
}

#[test]
fn bridge_preserves_drafts_settings_and_delivery_history_without_replaying() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("desktop.json");
    let mut value = legacy();
    value["server"] = json!("https://factory.example");
    value["credential_file"] = json!("/private/token");
    value["language"] = serde_json::to_value(crate::i18n::Language::German).unwrap();
    value["task_keep_open"] = json!(true);
    value["form_drafts"] = json!([{
        "server":"https://factory.example", "title":"Saved form", "help":"Help",
        "method":"POST", "path":"/v1/history", "body":{"messages":[{"text":"Preserve me","future_native_field":42}]}
    }]);
    value["pending"] = json!([{
        "id":12, "server":"https://factory.example", "method":"POST", "path":"/v1/tasks/submit",
        "body":{"request_id":RequestId::new(), "prompt":"Do not restart"}, "label":"Intent"
    }]);
    value["pending_chat_prompts"] = json!({"12":"Saved prompt"});
    let project = ProjectId::new();
    let draft = json!({
        "server":"https://factory.example", "project":project, "ticket":null,
        "revision":7, "prompt":"Saved intent", "images":[{"name":"image.png","mime":"image/png","data":"AA=="}],
        "files":[{"name":"notes.txt","mime":"text/plain","data":"dGV4dA=="}],
        "requested_session":null, "requested_runner":null,
        "include_project_knowledge":true, "grill_me":true,
        "implementer":{"access_id":"provider","model_id":"model"}, "local_mcps":["reference"],
        "model_loaded":true
    });
    value["task_drafts"] = json!([draft.clone()]);
    value["session_prompts"] = json!([{"id":RequestId::new(), "draft":draft.clone()}]);
    value["offline_tasks"] = json!([{
        "id":RequestId::new(), "draft":draft, "project_name":"Project",
        "edit":null, "sync_request":12, "sync_error":null
    }]);
    value["cached_projects"] = json!([{
        "server":"https://factory.example", "projects":[{
            "id":project, "revision":7, "name":"Project", "repository":"factory:managed",
            "base_branch":"main", "created_unix_ms":123,
            "runner_mapping":"automatic", "key":"PROJECT", "deleted":false, "max_sessions":3,
            "paused":false, "runner_bindings":{}, "mirrors":{}, "setup":null, "logo":null
        }]
    }]);
    let historical_write = json!({
        "form":null, "label":"Saved settings", "method":"PUT", "path":"/v1/project/settings",
        "body":{"history":[{"native_option":"preserve"}]}, "retry":12
    });
    value["project_saves"] = json!([{
        "server":"https://factory.example", "project":project,
        "batch":{"remaining":[historical_write.clone()], "current":[historical_write,12],
            "retry_needed":true, "saved":1}
    }]);
    value["merger_submissions"] = json!([{
        "server":"https://factory.example", "project":project,
        "local_request":13, "request":RequestId::new(),
        "prompt":"Historical merger prompt", "command":null
    }]);
    let expected_body = value["form_drafts"][0]["body"].clone();
    fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();

    let settings = format::load_settings_in(directory.path()).unwrap();
    assert_eq!(settings.server, "https://factory.example");
    assert_eq!(settings.language, crate::i18n::Language::German);
    assert!(settings.task_keep_open);
    assert_eq!(settings.form_drafts[0].body, expected_body);
    assert_eq!(settings.task_drafts[0].prompt, "Saved intent");
    assert!(settings.task_drafts[0].include_project_knowledge);
    assert_eq!(settings.task_drafts[0].grill_me, Some(true));
    assert_eq!(settings.task_drafts[0].files[0].data, "dGV4dA==");
    assert_eq!(settings.session_prompts[0].draft.images[0].data, "AA==");
    assert_eq!(settings.offline_tasks[0].draft.prompt, "Saved intent");
    assert!(settings.offline_tasks[0].sync_request.is_none());
    assert_eq!(settings.cached_projects[0].projects[0].name, "Project");
    assert!(settings.pending.is_empty());
    assert!(settings.pending_chat_prompts.is_empty());
    assert!(settings.pending_direct_actions.is_empty());
    assert!(settings.project_saves.is_empty());
    assert!(settings.merger_submissions.is_empty());
    let retired = settings.bridge_retired_delivery.as_ref().unwrap();
    assert_eq!(retired["pending"][0]["body"]["prompt"], "Do not restart");
    assert_eq!(retired["pending_chat_prompts"]["12"], "Saved prompt");
    assert_eq!(retired["offline_sync_requests"][0]["request"], 12);
    assert_eq!(
        retired["project_saves"][0]["batch"]["current"][0]["body"]["history"][0]["native_option"],
        "preserve"
    );
    assert_eq!(
        retired["project_saves"][0]["batch"]["remaining"][0]["retry"],
        12
    );
    assert_eq!(
        retired["merger_submissions"][0]["prompt"],
        "Historical merger prompt"
    );
    let migrated = fs::read(&path).unwrap();
    let disk: Value = serde_json::from_slice(&migrated).unwrap();
    assert_eq!(disk["format"], "yoloforge-desktop");
    assert_eq!(disk["version"], 1);
    assert!(disk["data"].get("server").is_none());
    assert!(disk["data"].get("credential_file").is_none());
    let connection: Value =
        serde_json::from_slice(&fs::read(directory.path().join("last-factory.json")).unwrap())
            .unwrap();
    assert_eq!(connection["format"], "yoloforge-connection");
    assert_eq!(connection["data"]["server"], "https://factory.example");
    let reopened = format::load_settings_in(directory.path()).unwrap();
    assert!(reopened.pending.is_empty());
    assert_eq!(
        reopened.bridge_retired_delivery,
        settings.bridge_retired_delivery
    );
    assert_eq!(
        fs::read(path).unwrap(),
        migrated,
        "no repeat migration on normal reads"
    );
}

#[test]
fn v1_session_prompt_without_dependencies_or_reasoning_restores_factory_and_survives_exit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let profile = RememberedFactory {
        local: Some(false),
        server: "https://factory.example".into(),
        credential_file: dir.path().join("remote.token"),
    };
    let connection = RememberedConnection::Connected(profile.clone());
    write_remembered_factory(dir.path(), &connection).unwrap();
    let mut settings = format::load_settings_in(dir.path()).unwrap();
    settings.session_prompts.push(SessionPromptDraft {
        id: RequestId::new(),
        draft: serde_json::from_value(json!({
            "server": profile.server, "project": ProjectId::new(), "revision": 7,
            "prompt": "Keep this draft", "images": [], "files": [],
            "base": {"content":"original","model_known":false}
        }))
        .unwrap(),
    });
    format::save_settings_in(dir.path(), &settings).unwrap();
    let expected: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let mut old = expected.clone();
    // Keep the historical shape fixed so future fields cannot silently enter the fixture.
    old["data"]["session_prompts"][0]["draft"] = json!({
        "server": profile.server, "project": settings.session_prompts[0].draft.project,
        "ticket": null, "revision": 7, "prompt": "Keep this draft", "images": [], "files": [],
        "base": {"content":"original","model_known":false,"implementer":null},
        "queue_resolution": null, "edit_token": null, "requested_session": null,
        "requested_runner": null, "include_project_knowledge": false, "grill_me": null,
        "implementer": null, "local_mcps": null, "model_loaded": false
    });
    fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();

    let restored = format::load_settings_in(dir.path()).unwrap();
    assert_eq!(restored.session_prompts[0].draft.depends_on, None);
    assert_eq!(restored.startup_server(String::new()), profile.server);
    assert_eq!(
        restored.credential_for(&profile.server),
        Some(&profile.credential_file)
    );
    assert_eq!(
        restored.session_prompts[0].draft.reasoning,
        Reasoning::Inherit
    );
    write_remembered_factory(dir.path(), &connection).unwrap();
    format::save_settings_in(dir.path(), &restored).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap(),
        expected
    );
    assert_eq!(
        format::load_settings_in(dir.path()).unwrap().server,
        profile.server
    );
}

#[test]
fn current_local_settings_are_fenced_before_load_and_overwrite() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("desktop.json");
    let settings = format::load_settings_in(directory.path()).unwrap();
    let fresh: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(fresh["version"], 1);
    for version in [json!(2), json!(-1), json!("1"), Value::Null] {
        let mut bad = fresh.clone();
        bad["version"] = version;
        fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
        let before = fs::read(&path).unwrap();
        assert!(format::load_settings_in(directory.path())
            .err()
            .unwrap()
            .to_string()
            .contains("version"));
        assert!(format::save_settings_in(directory.path(), &settings).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
    }
    let mut missing = fresh.clone();
    missing["data"]
        .as_object_mut()
        .unwrap()
        .remove("task_drafts");
    fs::write(&path, serde_json::to_vec(&missing).unwrap()).unwrap();
    assert!(format::load_settings_in(directory.path()).is_err());
    assert!(format::save_settings_in(directory.path(), &settings).is_err());

    let mut unknown = fresh;
    unknown["data"]["future_history"] = json!([{"text":"Must not disappear"}]);
    fs::write(&path, serde_json::to_vec(&unknown).unwrap()).unwrap();
    let before = fs::read(&path).unwrap();
    assert!(format::load_settings_in(directory.path()).is_err());
    assert!(format::save_settings_in(directory.path(), &settings).is_err());
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn bridge_rejects_unknown_nested_data_and_unrecognized_shapes_before_writing() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("desktop.json");
    let mut nested = legacy();
    nested["local_copies"] = json!([{
        "server":"https://factory.example", "project":ProjectId::new(),
        "path":"/project", "unrecognized_history":{"text":"preserve"}
    }]);
    for value in [
        json!([]),
        nested,
        json!({"format":"unknown","version":1,"data":{}}),
    ] {
        let original = serde_json::to_vec(&value).unwrap();
        fs::write(&path, &original).unwrap();
        assert!(format::load_settings_in(directory.path()).is_err());
        assert!(format::save_settings_in(directory.path(), &Settings::default()).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
    }
}

#[test]
fn bridge_normalizes_known_missing_142_fields_but_current_reader_never_defaults_them() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("desktop.json");
    fs::write(&path, br#"{"task_keep_open":true,"page":"Questions"}"#).unwrap();
    let imported = format::load_settings_in(directory.path()).unwrap();
    assert!(imported.task_keep_open);
    assert_eq!(imported.page, crate::model::Page::Tasks);
    let mut current: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    current["data"]
        .as_object_mut()
        .unwrap()
        .remove("task_keep_open");
    fs::write(&path, serde_json::to_vec(&current).unwrap()).unwrap();
    assert!(format::load_settings_in(directory.path()).is_err());
}

#[test]
fn connection_bridge_is_one_time_explicit_and_version_fenced() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("last-factory.json");
    fs::write(
        &path,
        serde_json::to_vec(&json!({
            "server":LOCAL_FACTORY_URL, "credential_file":"/private/token"
        }))
        .unwrap(),
    )
    .unwrap();
    let connection = read_remembered_factory(directory.path()).unwrap().unwrap();
    let RememberedConnection::Connected(profile) = &connection else {
        panic!("connection")
    };
    assert_eq!(profile.local, Some(true));
    assert!(profile.starts_local());
    let bytes = fs::read(&path).unwrap();
    assert_eq!(
        read_remembered_factory(directory.path()).unwrap(),
        Some(connection)
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let mut bad: Value = serde_json::from_slice(&bytes).unwrap();
    bad["version"] = json!(99);
    fs::write(&path, serde_json::to_vec(&bad).unwrap()).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(read_remembered_factory(directory.path()).is_err());
    assert!(
        write_remembered_factory(directory.path(), &RememberedConnection::Disconnected(()))
            .is_err()
    );
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn future_connection_prevents_any_desktop_import_write() {
    let directory = tempfile::tempdir().unwrap();
    let desktop = directory.path().join("desktop.json");
    let connection = directory.path().join("last-factory.json");
    let original = serde_json::to_vec(&legacy()).unwrap();
    fs::write(&desktop, &original).unwrap();
    let future = br#"{"format":"yoloforge-connection","version":2,"data":null}"#;
    fs::write(&connection, future).unwrap();
    assert!(format::load_settings_in(directory.path()).is_err());
    assert_eq!(fs::read(desktop).unwrap(), original);
    assert_eq!(fs::read(connection).unwrap(), future);
}

#[test]
fn explicit_disconnect_wins_import_and_current_settings_have_no_credential_fallback() {
    let directory = tempfile::tempdir().unwrap();
    write_remembered_factory(directory.path(), &RememberedConnection::Disconnected(())).unwrap();
    let mut value = legacy();
    value["server"] = json!(LOCAL_FACTORY_URL);
    value["credential_file"] = json!("/private/old-token");
    fs::write(
        directory.path().join("desktop.json"),
        serde_json::to_vec(&value).unwrap(),
    )
    .unwrap();
    let settings = format::load_settings_in(directory.path()).unwrap();
    assert!(settings.server.is_empty());
    assert!(settings.credential_file.is_none());
    // Even losing the separate profile cannot resurrect desktop credentials.
    fs::remove_file(directory.path().join("last-factory.json")).unwrap();
    let restored = format::load_settings_in(directory.path()).unwrap();
    assert!(restored.server.is_empty());
    assert!(restored.credential_file.is_none());
}

#[test]
fn future_local_format_is_rejected_before_creating_a_desktop_identity() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("desktop.json");
    let future = br#"{"format":"yoloforge-desktop","version":2,"data":{}}"#;
    fs::write(&path, future).unwrap();
    assert!(desktop_client_id_in(directory.path()).is_err());
    assert!(!directory.path().join("desktop-client-id").exists());
    assert_eq!(fs::read(path).unwrap(), future);
}

#[test]
fn stateless_failed_startup_cannot_overwrite_settings_after_file_becomes_readable() {
    let dir = tempfile::tempdir().unwrap();
    let mut original = format::load_settings_in(dir.path()).unwrap();
    original.task_keep_open = true;
    original
        .pending_chat_prompts
        .insert(42, "Entwurf 🦀\n".repeat(100_000));
    format::save_settings_in(dir.path(), &original).unwrap();
    let path = dir.path().join("desktop.json");
    let before = fs::read(&path).unwrap();
    let failed = Err(anyhow::Error::from(std::io::Error::from(
        std::io::ErrorKind::PermissionDenied,
    )));
    let fallback = Settings::from_startup(&failed);
    assert!(format::save_settings_in(dir.path(), &fallback.clone()).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    let restored = format::load_settings_in(dir.path()).unwrap();
    assert!(restored.task_keep_open);
    assert_eq!(restored.pending_chat_prompts, original.pending_chat_prompts);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn stateless_v1_cached_projects_accept_new_defaults_without_losing_desktop_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("desktop.json");
    let mut settings = format::load_settings_in(dir.path()).unwrap();
    settings
        .pending_chat_prompts
        .insert(7, "keep my draft".into());
    let project = ProjectId::new();
    settings.local_copies.push(LocalCopy {
        server: "https://factory.example".into(),
        project,
        path: r"C:\Repos\YoloForge".into(),
        import_existing: false,
    });
    settings.cached_projects = serde_json::from_value(json!([{"server":"https://factory.example","projects":[
        {"id":project,"revision":1,"name":"Old","repository":"factory:managed","base_branch":"main","created_unix_ms":1},
        {"id":ProjectId::new(),"revision":2,"name":"New","repository":"factory:managed","base_branch":"main","created_unix_ms":2,"cross_project_logs":true}
    ]}])).unwrap();
    format::save_settings_in(dir.path(), &settings).unwrap();
    let mut doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let old = &mut doc["data"]["cached_projects"][0]["projects"][0];
    assert_eq!(
        old.as_object_mut().unwrap().remove("cross_project_logs"),
        Some(json!(false))
    );
    let original = serde_json::to_vec(&doc).unwrap();
    fs::write(&path, &original).unwrap();
    let mut loaded = format::load_settings_in(dir.path()).unwrap();
    assert!(!loaded.cached_projects[0].projects[0].cross_project_logs);
    assert!(loaded.cached_projects[0].projects[1].cross_project_logs);
    assert_eq!(fs::read(&path).unwrap(), original);
    loaded.task_keep_open = true;
    format::save_settings_in(dir.path(), &loaded).unwrap();
    let restarted = format::load_settings_in(dir.path()).unwrap();
    assert!(restarted.task_keep_open);
    assert_eq!(restarted.local_copies, settings.local_copies);
    assert_eq!(
        restarted.pending_chat_prompts,
        settings.pending_chat_prompts
    );
    assert!(restarted.cached_projects[0].projects[1].cross_project_logs);
    for (field, invalid) in [
        ("cross_project_logs", json!("false")),
        ("future_field", json!(true)),
        ("id", Value::Null),
    ] {
        let mut bad = doc.clone();
        bad["data"]["cached_projects"][0]["projects"][0][field] = invalid;
        let bytes = serde_json::to_vec(&bad).unwrap();
        fs::write(&path, &bytes).unwrap();
        assert!(format::load_settings_in(dir.path()).is_err());
        assert!(format::save_settings_in(dir.path(), &loaded).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn writable_defaults_cannot_overwrite_rejected_data() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("desktop.json");
    for rejected in [
        br#"{"format":"yoloforge-desktop","version":2,"data":{"history":["keep"]}}"#.as_slice(),
        br#"{"unknown_history":[{"text":"do not discard"}]}"#.as_slice(),
    ] {
        fs::write(&path, rejected).unwrap();
        // A fresh writable Settings must not replace a rejected document either.
        assert!(format::save_settings_in(directory.path(), &Settings::default()).is_err());
        assert_eq!(fs::read(&path).unwrap(), rejected);
    }
}

#[test]
fn rejected_settings_stop_startup_before_remembered_connection_or_automatic_restore() {
    use crate::app::App;

    let source = crate::tests::fixture();
    STARTUP_DIR.with(|dir| dir.set(tempfile::tempdir().unwrap()).unwrap());
    let directory = data_dir().unwrap();
    let path = directory.join("desktop.json");
    let rejected = br#"{"format":"yoloforge-desktop","version":2,"data":{}}"#;
    save_remembered_factory(&RememberedFactory {
        local: Some(false),
        server: "https://remembered.invalid".into(),
        credential_file: directory.join("token"),
    })
    .unwrap();
    assert_eq!(
        load_settings().unwrap().server,
        "https://remembered.invalid"
    );
    fs::write(&path, rejected).unwrap();
    let reason = "unsupported yoloforge-desktop version: 2";
    let app = App::new(&egui::Context::default(), String::new(), None, None);
    assert!(app.error.as_ref().unwrap().contains(reason));
    assert!(app.server.is_empty());
    assert!(app.settings.credential_file.is_none());
    assert!(app.local_runners.is_empty());
    assert!(app.local_startup.is_none());
    assert!(!app.connecting && !app.online);
    assert!(app.dialog.is_none());

    let error = app.backend.flush(app.settings.clone()).unwrap_err();
    assert!(format!("{error:#}").contains(reason), "{error:#}");
    assert_eq!(fs::read(path).unwrap(), rejected);

    let project = source.settings.project.unwrap();
    let window = App::project_window(&egui::Context::default(), &source, project);
    assert_eq!(window.settings.project, Some(project));
    assert_eq!(window.server, source.server);
    assert!(window.error.is_none());
}

#[test]
fn omitted_project_fields_are_import_only_and_current_documents_must_be_canonical() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("desktop.json");
    let mut old = legacy();
    old["cached_projects"] = json!([{"server":"https://factory.example","projects":[{
        "id":ProjectId::new(), "revision":1, "name":"Project", "repository":"factory:managed",
        "base_branch":"main", "created_unix_ms":1, "logo":null, "runner_mapping":null,
        "setup":null, "key":"", "runner_bindings":{}, "mirrors":{}
    }]}]);
    fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
    let imported = format::load_settings_in(directory.path()).unwrap();
    assert_eq!(imported.cached_projects[0].projects[0].name, "Project");
    let canonical: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for (field, empty) in [
        ("logo", Value::Null),
        ("runner_mapping", Value::Null),
        ("setup", Value::Null),
        ("key", json!("")),
        ("runner_bindings", json!({})),
        ("mirrors", json!({})),
    ] {
        assert!(canonical["data"]["cached_projects"][0]["projects"][0]
            .get(field)
            .is_none());
        let mut noncanonical = canonical.clone();
        noncanonical["data"]["cached_projects"][0]["projects"][0][field] = empty;
        let original = serde_json::to_vec(&noncanonical).unwrap();
        fs::write(&path, &original).unwrap();
        let error = format::load_settings_in(directory.path())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(field), "{error}");
        assert!(format::save_settings_in(directory.path(), &imported).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
    }
    // Import normalization must not become an arbitrary unknown-null filter.
    old["cached_projects"][0]["projects"][0]["future_history"] = Value::Null;
    let original = serde_json::to_vec(&old).unwrap();
    fs::write(&path, &original).unwrap();
    assert!(format::load_settings_in(directory.path()).is_err());
    assert_eq!(fs::read(path).unwrap(), original);
}

#[test]
fn historical_operations_are_raw_inert_documents_not_current_request_dtos() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("desktop.json");
    let mut old = legacy();
    let create = json!({
        "request_id":RequestId::new(), "name":"Old project", "repository":"factory:managed",
        "base_branch":"main", "runner_mapping":"automatic"
    });
    let update = json!({
        "request_id":RequestId::new(), "expected_revision":1,
        "name":null, "repository":null, "base_branch":null, "runner_mapping":"automatic"
    });
    assert!(
        serde_json::from_value::<factory_protocol::CreateProject>(create.clone())
            .unwrap_err()
            .to_string()
            .contains("runner_mapping")
    );
    assert!(
        serde_json::from_value::<factory_protocol::UpdateProject>(update.clone())
            .unwrap_err()
            .to_string()
            .contains("runner_mapping")
    );
    let mut current_create = create.clone();
    current_create
        .as_object_mut()
        .unwrap()
        .remove("runner_mapping");
    assert!(serde_json::from_value::<factory_protocol::CreateProject>(current_create).is_ok());
    let mut current_update = update.clone();
    current_update
        .as_object_mut()
        .unwrap()
        .remove("runner_mapping");
    assert!(serde_json::from_value::<factory_protocol::UpdateProject>(current_update).is_ok());
    old["pending"] = json!([{
        "id":12, "server":"https://factory.example", "method":"POST", "path":"/v1/projects",
        "body":create, "label":"Historical create"
    }]);
    let write = json!({
        "form":null, "label":"Historical update", "method":"PUT", "path":"/v1/projects/old",
        "body":update, "retry":null
    });
    old["project_saves"] = json!([{
        "server":"https://factory.example", "project":ProjectId::new(),
        "batch":{"remaining":[write.clone()], "current":[write,12], "retry_needed":true, "saved":0}
    }]);
    old["merger_submissions"] = json!([{
        "server":"https://factory.example", "project":ProjectId::new(),
        "local_request":13, "request":RequestId::new(), "prompt":"Historical merger",
        "command":null, "legacy_receipt":{"native_payload":{"runner_mapping":"automatic"}}
    }]);
    fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
    let imported = format::load_settings_in(directory.path()).unwrap();
    assert!(imported.pending.is_empty());
    assert!(imported.project_saves.is_empty());
    assert!(imported.merger_submissions.is_empty());
    let history = imported.bridge_retired_delivery.as_ref().unwrap();
    for field in ["pending", "project_saves", "merger_submissions"] {
        assert_eq!(
            history[field], old[field],
            "{field}: preserve original JSON without DTO projection"
        );
    }
    format::save_settings_in(directory.path(), &imported).unwrap();
    let reopened = format::load_settings_in(directory.path()).unwrap();
    assert!(reopened.pending.is_empty());
    assert!(reopened.project_saves.is_empty());
    assert!(reopened.merger_submissions.is_empty());
    assert_eq!(
        reopened.bridge_retired_delivery,
        imported.bridge_retired_delivery
    );
}

#[test]
fn bridge_preserves_retired_global_knowledge_preference_without_runtime_fallback() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("desktop.json");
    for preference in [false, true] {
        let mut old = legacy();
        old["task_include_project_knowledge"] = json!(preference);
        fs::write(&path, serde_json::to_vec(&old).unwrap()).unwrap();
        let imported = format::load_settings_in(directory.path()).unwrap();
        assert_eq!(
            imported.bridge_retired_delivery.as_ref().unwrap()["retired_preferences"]
                ["task_include_project_knowledge"],
            preference
        );
        let current: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(current["data"]
            .get("task_include_project_knowledge")
            .is_none());
        let reopened = format::load_settings_in(directory.path()).unwrap();
        assert_eq!(
            reopened.bridge_retired_delivery,
            imported.bridge_retired_delivery
        );
        let mut invalid_current = current;
        invalid_current["data"]["task_include_project_knowledge"] = json!(preference);
        let original = serde_json::to_vec(&invalid_current).unwrap();
        fs::write(&path, &original).unwrap();
        assert!(format::load_settings_in(directory.path()).is_err());
        assert!(format::save_settings_in(directory.path(), &imported).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
    }
    let mut invalid_old = legacy();
    invalid_old["task_include_project_knowledge"] = json!("false");
    let original = serde_json::to_vec(&invalid_old).unwrap();
    fs::write(&path, &original).unwrap();
    assert!(format::load_settings_in(directory.path()).is_err());
    assert_eq!(fs::read(path).unwrap(), original);
}
