use super::*;
use serde_json::json;

#[test]
fn stateless_lease_changes_reuse_complete_archive_without_reloading_messages() {
    use factory_protocol::desktop_reads::{IntentContext, IntentRow};
    let intent = IntentRow {
        keep_active: false,
        depends_on: vec![],
        id: TicketId::new(),
        project_id: ProjectId::new(),
        revision: Revision(1),
        key: "T-1".into(),
        title: "Title".into(),
        intent_title: None,
        has_prompt: false,
        preview: String::new(),
        status: TicketState::Done,
        state_changed_unix_ms: 1,
        draft: false,
        execution_command: None,
        requested_session: None,
        requested_runner: None,
        routing_note: String::new(),
        priority: 1,
        created_unix_ms: 42,
        updated_unix_ms: 42,
        attachment_count: 0,
    };
    let id = CommandId::new();
    let mut document = IntentDocument {
        payload: intent.list_ticket(),
        context: IntentContext {
            intent,
            workspaces: Default::default(),
            review_outcomes: Default::default(),
            integration: None,
            integration_pending: false,
            problem: None,
            runner_offline: false,
            streams: vec![],
            commands: vec![],
            questions: vec![],
            next_before: None,
        },
        archives: [(
            id,
            factory_protocol::ArchiveWindow {
                status: None,
                entries: vec![],
                positions: Default::default(),
                next_after: 0,
                next_before: None,
                latest_sequence: 0,
                more_newer: false,
            },
        )]
        .into(),
        inputs: factory_protocol::intent_history::InputPage {
            entries: vec![],
            next_before: None,
        },
        history: factory_protocol::TaskHistoryPage {
            entries: vec![],
            next_before: None,
        },
        settings: factory_protocol::IntentSettings {
            dependencies: vec![],
            revision: Revision(1),
            include_project_knowledge: true,
            grill_me: false,
            local_mcps: vec![],
            models: None,
        },
    };
    let fill = |doc: &mut IntentDocument| {
        doc.archives
            .get_mut(&id)
            .unwrap()
            .entries
            .push(factory_core::ArchivedMessage {
                sequence: 1,
                sample_revision: 1,
                captured_unix_ms: 2,
                message: json!({"id":"msg","text":"Original"}),
            });
        Ok(())
    };
    let cache = Documents::default();
    let first = cache.resolve(document.clone(), [1; 32], fill).unwrap();
    document.context.runner_offline = true;
    let next = cache
        .resolve(document.clone(), [1; 32], |_| {
            panic!("reloaded unchanged messages")
        })
        .unwrap();
    assert_ne!(first.tag, next.tag);
    let mut expected = document.clone();
    fill(&mut expected).unwrap();
    assert_eq!(next.json, serde_json::to_vec(&expected).unwrap());
    let corrected = cache
        .resolve(document, [2; 32], |doc| {
            fill(doc)?;
            doc.archives.get_mut(&id).unwrap().entries[0].message["text"] = json!("Correction");
            Ok(())
        })
        .unwrap();
    assert_ne!(next.tag, corrected.tag);
}

#[test]
fn stateless_archive_reuse_is_independent_of_context_but_tracks_status_and_corrections() {
    let old=br#"{"context":{"archives":false},"archives":{"a":{"entries":[{"text":"a\u0020b","n":1.00}]}},"settings":{}}"#;
    let archives = serialized_archives(old).unwrap();
    assert_eq!(
        archives.get(),
        r#"{"a":{"entries":[{"text":"a\u0020b","n":1.00}]}}"#
    );
    let status = json!({"a":{"revision":1,"final_scan_complete":false}});
    let key = archive_identity([1; 32], &status).unwrap();
    assert_ne!(key, archive_identity([2; 32], &status).unwrap());
    assert_ne!(
        key,
        archive_identity(
            [1; 32],
            &json!({"a":{"revision":1,"final_scan_complete":true}})
        )
        .unwrap()
    );
    assert_ne!(key, archive_identity([1; 32], &json!({})).unwrap());
}
