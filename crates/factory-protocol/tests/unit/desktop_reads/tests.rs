use super::*;
#[test]
fn compact_intent_dependencies_roundtrip_and_older_rows_remain_readable() {
    let dependencies = vec![TicketId::new(), TicketId::new()];
    let ticket: factory_core::Ticket = serde_json::from_value(serde_json::json!({
        "id":TicketId::new(),"project_id":ProjectId::new(),"revision":1,"key":"INT-1",
        "title":"row","description":"","acceptance_criteria":"","priority":1,
        "status":"backlog","created_unix_ms":1,"updated_unix_ms":1,
        "depends_on":dependencies,
    }))
    .unwrap();
    let mut wire = serde_json::to_value(IntentRow::from_ticket(&ticket)).unwrap();
    let row: IntentRow = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(row.list_ticket().depends_on, dependencies);
    wire.as_object_mut().unwrap().remove("depends_on");
    let older: IntentRow = serde_json::from_value(wire).unwrap();
    assert!(older.list_ticket().depends_on.is_empty());
}

#[path = "complete_overview.rs"]
mod complete_overview;
#[test]
fn byte_budget_reuses_shared_facts_and_preserves_keyset_edges_both_ways() {
    let project = ProjectId::new();
    let make = || {
        let snapshot = serde_json::from_value(serde_json::json!({
            "protocol_version":crate::PROTOCOL_VERSION,"server_version":"test",
            "boot_id":factory_core::BootId::new(),"revision":7,"runners":[],
        }))
        .unwrap();
        let rows = (1..=4)
            .rev()
            .map(|time| {
                let ticket: factory_core::Ticket = serde_json::from_value(serde_json::json!({
                    "id":TicketId::new(),"project_id":project,"revision":1,"key":"INT-1",
                    "title":"row","description":"","acceptance_criteria":"","priority":1,
                    "status":"backlog","created_unix_ms":time,"updated_unix_ms":time,
                }))
                .unwrap();
                IntentRow::from_ticket(&ticket)
            })
            .collect::<Vec<_>>();
        ViewResponse {
            runner_offline: false,
            overview_counts: Some(OverviewCounts {
                orchestrator: 100,
                ..Default::default()
            }),
            activity_counts: None,
            direct_counts: None,
            navigation: None,
            project_picker: Default::default(),
            previous: None,
            next: None,
            next_sequence: None,
            counts: vec![],
            snapshot,
            rows,
        }
    };
    for reverse in [false, true] {
        let mut page = make();
        let rows = page.rows.clone();
        let counts = page.overview_counts;
        let revision = page.snapshot.revision;
        assert!(shrink_intent_page(&mut page, reverse));
        let expected = if reverse { &rows[2..] } else { &rows[..2] };
        assert_eq!(page.rows, expected);
        let edge = if reverse {
            page.rows.first()
        } else {
            page.rows.last()
        }
        .unwrap();
        let cursor = if reverse { &page.previous } else { &page.next };
        assert_eq!(cursor.as_ref().unwrap().id, edge.id.to_string());
        assert_eq!(cursor.as_ref().unwrap().sort_key, edge.created_unix_ms);
        assert_eq!(page.overview_counts, counts);
        assert_eq!(page.snapshot.revision, revision);
        assert!(shrink_intent_page(&mut page, reverse));
        assert!(!shrink_intent_page(&mut page, reverse));
    }
}

#[test]
fn desktop_queries_reject_retired_snapshot_sync_negotiation() {
    let query: ViewQuery = serde_json::from_str("{}").unwrap();
    assert!(serde_json::to_value(&query)
        .unwrap()
        .get("independent_sync_status")
        .is_none());
    for value in [false, true] {
        assert!(serde_json::from_value::<ViewQuery>(
            serde_json::json!({"independent_sync_status":value})
        )
        .is_err());
    }
}
#[test]
fn intent_context_is_metadata_only_even_when_original_prompt_and_files_are_large() {
    let prompt = "original private input ".repeat(20_000);
    let file = factory_core::PromptFile::from_bytes(
        "original.bin".into(),
        &b"original file bytes".repeat(20_000),
    )
    .unwrap();
    let ticket: factory_core::Ticket = serde_json::from_value(serde_json::json!({
        "id":TicketId::new(),"project_id":ProjectId::new(),"revision":1,"key":"INT-1",
        "title":"Selected intent","description":prompt,"prompt":prompt,"acceptance_criteria":"",
        "priority":1,"status":"backlog","created_unix_ms":1,"updated_unix_ms":1,"files":[file]
    }))
    .unwrap();
    let context = IntentContext {
        workspaces: Default::default(),
        integration_pending: false,
        review_outcomes: Default::default(),
        integration: None,
        intent: IntentRow::from_ticket(&ticket),
        streams: vec![],
        commands: vec![],
        questions: vec![],
        next_before: None,
        problem: None,
        runner_offline: false,
    };
    let value = serde_json::to_value(&context).unwrap();
    assert_eq!(value["integration_pending"], false);
    let mut legacy = value.clone();
    legacy
        .as_object_mut()
        .unwrap()
        .remove("integration_pending");
    let legacy: IntentContext = serde_json::from_value(legacy).unwrap();
    assert!(
        !legacy.integration_pending,
        "Older servers do not advertise a pending projection"
    );
    assert!(
        legacy.workspaces.is_empty(),
        "Older servers can omit workspace paths"
    );
    assert!(
        value.get("ticket").is_none(),
        "Do not disguise display metadata as a complete ticket"
    );
    for field in [
        "prompt",
        "files",
        "images",
        "description",
        "acceptance_criteria",
    ] {
        assert!(
            value["intent"].get(field).is_none(),
            "Original field {field} leaked into display context"
        );
    }
    assert_eq!(context.intent.preview.chars().count(), 320);
    assert!(context.intent.preview.ends_with('…'));
    assert_eq!(context.intent.attachment_count, 1);
    assert_eq!(context.intent.depends_on, ticket.depends_on);
    assert!(serde_json::to_vec(&context).unwrap().len() < RESPONSE_LIMIT);
    assert_eq!(ticket.prompt.as_deref(), Some(prompt.as_str()));
    assert!(
        !ticket.files[0].data.is_empty(),
        "Creating metadata must not change originals"
    );
}

#[test]
fn session_context_workspace_projection_is_optional_and_roundtrips_unicode_paths() {
    let legacy = serde_json::json!({"streams":[],"commands":[],"questions":[],"next_before":null});
    let mut context: SessionContext = serde_json::from_value(legacy).unwrap();
    assert!(context.workspaces.is_empty());
    let command = CommandId::new();
    context
        .workspaces
        .insert(command, "/worker/Projekt ü/space & 'quoted'".into());
    let decoded: SessionContext =
        serde_json::from_slice(&serde_json::to_vec(&context).unwrap()).unwrap();
    assert_eq!(decoded.workspaces, context.workspaces);
}

#[test]
fn maximum_list_page_has_no_detail_fields_and_fits_uncompressed_budget() {
    let rows = (0..PAGE_SIZE)
        .map(|i| IntentRow {
            keep_active: false,
            depends_on: vec![],
            id: TicketId::new(),
            project_id: ProjectId::new(),
            revision: Revision(1),
            key: "P-123456".into(),
            title: "🔧".repeat(160),
            intent_title: Some("🔧".repeat(160)),
            has_prompt: true,
            preview: "🔧".repeat(320),
            status: TicketState::InProgress,
            draft: false,
            execution_command: Some(CommandId::new()),
            created_unix_ms: i as u64,
            requested_session: None,
            requested_runner: None,
            routing_note: "🔧".repeat(320),
            priority: 1,
            updated_unix_ms: i as u64,
            state_changed_unix_ms: i as u64,
            attachment_count: 100,
        })
        .collect();
    let raw = serde_json::to_vec(&IntentPage { rows, next: None }).unwrap();
    assert!(raw.len() < RESPONSE_LIMIT, "{} bytes", raw.len());
    let value: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    let row = value["rows"][0].as_object().unwrap();
    for field in [
        "prompt",
        "files",
        "images",
        "commands",
        "result",
        "agent_spec",
        "history",
    ] {
        assert!(
            !row.contains_key(field),
            "{field} must be fetched through details"
        );
    }
}

#[test]
fn normal_response_guard_rejects_accidental_original_bodies() {
    let snapshot: super::super::Snapshot = serde_json::from_value(serde_json::json!({
        "protocol_version":super::super::PROTOCOL_VERSION,"server_version":"test",
        "boot_id":factory_core::BootId::new(),"revision":0,"runners":[],
    }))
    .unwrap();
    let mut response = ViewResponse {
        runner_offline: false,
        overview_counts: Some(OverviewCounts {
            acceptance: 1_000_000,
            ..Default::default()
        }),
        activity_counts: Some(ActivityCounts {
            active: 0,
            archive: 1_000_000,
        }),
        direct_counts: Some(ActivityCounts {
            active: 32,
            archive: 67,
        }),
        navigation: Some(NavigationCounts {
            sync_revision: Some(9),
            overview_attention: Some(OverviewAttention::Blocked),
            overview_waiting_acceptance: false,
            overview_wait_yellow_at_ms: None,
            project_id: ProjectId::new(),
            intents: 1_000_000,
            drafts: 100_000,
            working_sessions: 10_000,
            activity_working: 10_000,
            activity_open: 10_000,
            working_agents: Some(10_000),
            directs_attention: Some(DirectsAttention::NeedsInput),
            sync_attention: true,
            directs_open: Some(32),
        }),
        project_picker: Default::default(),
        previous: None,
        snapshot,
        rows: vec![],
        next: None,
        next_sequence: None,
        counts: vec![],
    };
    assert!(encode_view_response(&response, "tasks").unwrap().len() < 2000);
    let mut wire = serde_json::to_value(&response).unwrap();
    assert!(wire.get("project_picker").is_none());
    assert_eq!(
        wire["direct_counts"],
        serde_json::json!({"active": 32, "archive": 67})
    );
    assert_eq!(wire["navigation"]["directs_open"], serde_json::json!(32));
    assert_eq!(
        serde_json::from_slice::<ViewResponse>(&encode_view_response(&response, "tasks").unwrap())
            .unwrap()
            .navigation,
        response.navigation,
        "The server response must carry the project-wide chat total to clients"
    );
    wire.as_object_mut().unwrap().remove("direct_counts");
    let legacy = serde_json::from_value::<ViewResponse>(wire).unwrap();
    assert!(legacy.direct_counts.is_none());
    assert!(legacy.project_picker.is_empty());
    let active = response.navigation.as_ref().unwrap().project_id;
    let other = ProjectId::new();
    response.project_picker.insert(
        active,
        ProjectPickerEntry {
            overview_attention: Some(OverviewAttention::Blocked),
            ..Default::default()
        },
    );
    response.project_picker.insert(
        other,
        ProjectPickerEntry {
            has_logo: true,
            overview_attention: Some(OverviewAttention::Questions),
            overview_waiting_acceptance: true,
            ..Default::default()
        },
    );
    let encoded = encode_view_response(&response, "tasks").unwrap();
    assert!(encoded.len() < 2000);
    assert_eq!(
        serde_json::from_slice::<ViewResponse>(&encoded)
            .unwrap()
            .project_picker,
        response.project_picker
    );
    response.snapshot.commands.push(serde_json::from_value(serde_json::json!({
        "id":factory_core::CommandId::new(),"stream_id":factory_core::StreamId::new(),
        "runner_id":factory_core::RunnerId::new(),"ownership_epoch":1,
        "kind":"run_agent","state":"succeeded","created_unix_ms":1,"result":null,
        "agent_spec":{"prompt":"original context".repeat(RESPONSE_LIMIT),
            "profile":{"toolchain":"","start_command":"","test_command":"","provider_id":"p","model_id":"m"}}
    })).unwrap());
    assert!(matches!(
        encode_view_response(&response, "tasks"),
        Err(ResponseEncodingError::TooLarge(_))
    ));
}
