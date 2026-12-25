use super::*;
#[test]
fn batched_intent_reads_preserve_requested_order_duplicates_and_original_inputs() {
    let first=legacy_ticket(&serde_json::json!({
        "id":TicketId::new(),"project_id":ProjectId::new(),"revision":1,"key":"INT-1",
        "title":"First","description":"Original","acceptance_criteria":"","priority":1,"status":"backlog",
        "created_unix_ms":1,"updated_unix_ms":1,
        "files":[{"name":"original.bin","mime":"application/octet-stream","data":"AP9B"}]
    }).to_string()).unwrap();
    let mut second=first.clone(); second.id=TicketId::new(); second.key="INT-2".into();
    let ordered=ordered_tickets(vec![second.clone(),first.clone()],&[first.id,second.id,first.id]).unwrap();
    assert_eq!(ordered,vec![first.clone(),second,first.clone()]);
    assert!(matches!(ordered_tickets(vec![first],&[TicketId::new()]),Err(StoreError::NotFound)));
}
#[test]
fn legacy_intent_decoder_keeps_ordered_inputs_and_refuses_unmodeled_fields() {
    let value = serde_json::json!({
        "id":TicketId::new(),"project_id":ProjectId::new(),"revision":7,"key":"INT-1",
        "draft":false,"status":"blocked","title":"Original","description":"Unverändert",
        "acceptance_criteria":"Original prüfen","priority":2,"prompt":"Originaler Prompt",
        "created_unix_ms":123,"updated_unix_ms":456,"state_changed_unix_ms":456,
        "depends_on":[TicketId::new(),TicketId::new()],
        "files":[{"name":"first.bin","mime":"application/octet-stream","data":"AP9B"},
            {"name":"second.bin","mime":"application/octet-stream","data":"AP9B"}]
    });
    let ticket = legacy_ticket(&value.to_string()).unwrap();
    assert_eq!(ticket.files[0].name, "first.bin");
    assert_eq!(ticket.files[1].name, "second.bin");
    assert_eq!(ticket.files[0].data, "AP9B");
    assert_eq!(ticket.depends_on.len(), 2);
    assert_eq!(ticket.status, TicketState::RecoveryQueued);
    assert_eq!(
        ticket_header_values(&ticket).len(),
        TICKET_COLUMNS.split(',').count()
    );
    let mut unknown = value.clone();
    unknown["native_unmodeled"] = serde_json::json!({"retain":"original"});
    assert!(legacy_ticket(&unknown.to_string()).is_err());
    unknown = value;
    unknown["files"][0]["native_unmodeled"] = serde_json::json!("retain");
    assert!(legacy_ticket(&unknown.to_string()).is_err());
}

#[test]
fn confirmed_integration_archive_rule_precedes_stale_execution_outcomes() {
    let sql = include_str!("../../../../postgres/071_ticket_archive.sql");
    // This historical view distinguishes Factory-cache and destination-main
    // receipts. Current canonical states no longer classify note prose.
    let confirmed = "WHEN t.status='done' AND t.routing_note='Ergebnis im Ziel-main bestätigt.' THEN true";
    assert!(sql.contains("WHEN t.status='done' AND t.routing_note='Ergebnis im Factory-Stand bestätigt.' THEN false"));
    let receipt = sql.find(&confirmed).unwrap();
    assert!(sql.find("WHEN t.draft THEN false").unwrap() < receipt);
    for stale in ["WHEN COALESCE(er.publication_conflict,false)",
        "WHEN execution.state<>'succeeded'", "WHEN execution.kind<>'run_agent'"] {
        assert!(receipt < sql.find(stale).unwrap());
    }
}

#[test]
fn intent_archive_conversion_preserves_all_existing_classification_rules() {
    let actual = include_str!("../../../../postgres/071_ticket_archive.sql");
    for forbidden in ["json", "desktop_metadata", "archive_metadata", "data", "regexp_replace"] {
        assert!(!actual.contains(forbidden), "071_ticket_archive.sql must not contain {forbidden}");
    }
    for required in [
        "LEFT JOIN command_agents ea",
        "LEFT JOIN command_progress ep",
        "LEFT JOIN command_results er",
        "LEFT JOIN command_workspaces cw",
        "cw.setup_runner IS NOT NULL",
        "NOT cw.git_present",
        "COALESCE(er.publication_conflict,false)",
        "COALESCE(er.publication_blocked,false)",
        "COALESCE(er.publication_confirmed,false)",
        "COALESCE(er.publication_prepared,false)",
        "q.state<>'answered'",
    ] {
        assert!(actual.contains(required), "071_ticket_archive.sql missing {required}");
    }
}
#[test]
fn stream_archive_conversion_changes_only_membership_lookup() {
    let legacy = include_str!("../../../../postgres/070_hot_path_metadata.sql")
        .split("CREATE OR REPLACE VIEW archived_intents AS")
        .nth(1)
        .unwrap()
        .split("\nANALYZE commands;")
        .next()
        .unwrap();
    let normalize = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let expected=normalize(legacy).replace(
        "SELECT c.id FROM streams s JOIN commands c ON c.stream_id=s.id WHERE (s.data::jsonb->'ticket_ids') ? t.id",
        "SELECT c.id FROM stream_memberships m JOIN commands c ON c.stream_id=m.stream_id WHERE m.ticket_id=t.id");
    assert_ne!(expected, normalize(legacy));
    let actual = include_str!("../../../../postgres/071_stream_archive.sql")
        .split("CREATE OR REPLACE VIEW archived_intents AS")
        .nth(1)
        .unwrap();
    assert_eq!(normalize(&expected), normalize(actual));
    let fixture = include_str!("../../../legacy_relational_state.sql")
        .split("CREATE OR REPLACE VIEW archived_intents AS")
        .nth(1)
        .unwrap()
        .split("\nDROP TABLE stream_memberships;")
        .next()
        .unwrap();
    assert_eq!(normalize(legacy), normalize(fixture));
}

#[test]
fn legacy_stream_decoder_refuses_unmodeled_fields_without_changing_original() {
    let mut value = serde_json::json!({
        "id":StreamId::new(),"project_id":ProjectId::new(),"revision":7,
        "goal":"Arbeitsstand erhalten","runner_id":RunnerId::new(),"ownership_epoch":19,
        "branch":"factory/test","ticket_ids":[TicketId::new(),TicketId::new()],
        "status":"waiting_input","created_unix_ms":123,
        "checkpoint":{"command_id":CommandId::new(),"commit":"a".repeat(40),
            "bundle_sha256":"b".repeat(64),"bundle_bytes":9876543210_u64}
    });
    let stream = legacy_stream(&value.to_string()).unwrap();
    assert_eq!(serde_json::to_value(&stream).unwrap(), value);
    assert_eq!(stream.ownership_epoch, 19);
    assert_eq!(stream.ticket_ids.len(), 2);
    assert_eq!(stream.checkpoint.unwrap().bundle_bytes, 9876543210);
    value["checkpoint"]["unmodeled"] = serde_json::json!("must survive");
    assert!(legacy_stream(&value.to_string()).is_err());
    value.as_object_mut().unwrap().remove("checkpoint");
    value["unknown"] = serde_json::json!({"native":"retain"});
    assert!(legacy_stream(&value.to_string()).is_err());
    value.as_object_mut().unwrap().remove("unknown");
    assert!(legacy_stream(&value.to_string())
        .unwrap()
        .checkpoint
        .is_none());
}
#[test]
fn migration_refreshes_only_existing_factory_runtime_project_views() {
    assert!(factory_project_view(
        "factory_runtime_7_1796341350013345649_0",
        "active_projects",
        true
    ));
    for schema in [
        "public",
        "factory_runtime_1_2",
        "factory_runtime_1_2_",
        "factory_runtime_1_2_3_extra",
        "factory_runtime_1_2_3\";DROP SCHEMA public;--",
    ] {
        assert!(!factory_project_view(schema, "active_projects", true));
    }
    assert!(!factory_project_view(
        "factory_runtime_1_2_3",
        "user_view",
        true
    ));
    assert!(!factory_project_view(
        "factory_runtime_1_2_3",
        "active_projects",
        false
    ));
}
#[test]
fn legacy_project_decoder_preserves_defaults_and_rejects_unmodeled_fields() {
    let project = Project {
        id: ProjectId::new(),
        revision: Revision(7),
        key: "TEST".into(),
        name: "Überblick".into(),
        repository: "factory:managed".into(),
        base_branch: "main".into(),
        created_unix_ms: 123,
        deleted: false,
        paused: true,
        max_sessions: 3,
        logo: None,
        runner_mapping: Some(ProjectRunnerMapping::Automatic),
        runner_bindings: Default::default(),
        mirrors: Default::default(),
        setup: None,
        profile: Default::default(),
    };
    let mut value = serde_json::to_value(&project).unwrap();
    assert_eq!(legacy_project(&value.to_string()).unwrap(), project);
    value["unmodeled"] = serde_json::json!({"secret":"must survive"});
    assert!(legacy_project(&value.to_string()).is_err());
    value.as_object_mut().unwrap().remove("unmodeled");
    value["runner_bindings"] = serde_json::json!({
        RunnerId::new().to_string():{"repository_path":"/repo","service_registration":"","unknown":true}
    });
    assert!(legacy_project(&value.to_string()).is_err());
    value.as_object_mut().unwrap().remove("runner_bindings");
    value.as_object_mut().unwrap().remove("profile");
    value.as_object_mut().unwrap().remove("max_sessions");
    value.as_object_mut().unwrap().remove("paused");
    let restored = legacy_project(&value.to_string()).unwrap();
    assert_eq!(restored.max_sessions, default_session_limit());
    assert!(!restored.paused);
    assert_eq!(restored.profile, ExecutionProfile::default());
}

#[test]
fn stream_statuses_round_trip_without_json() {
    for value in [
        StreamState::Idle,
        StreamState::Queued,
        StreamState::Running,
        StreamState::WaitingInput,
        StreamState::Pausing,
        StreamState::Paused,
        StreamState::Blocked,
        StreamState::Review,
        StreamState::Completed,
        StreamState::Failed,
    ] {
        assert_eq!(read_stream_status(stream_status(value)).unwrap(), value);
    }
    assert!(read_stream_status("unknown").is_err());
}

#[test]
fn context_tokenizers_round_trip_without_json() {
    for value in [
        ContextTokenizer::Cl100kBase,
        ContextTokenizer::O200kBase,
        ContextTokenizer::P50kBase,
    ] {
        assert_eq!(read_tokenizer(tokenizer(value)).unwrap(), value);
    }
    assert!(read_tokenizer("unknown").is_err());
}
#[test]
fn ticket_statuses_round_trip_without_json() {
    for &value in TicketState::ALL {
        assert_eq!(read_status(ticket_status(value)).unwrap(), value);
    }
    assert!(read_status("unknown").is_err());
}
