#[tokio::test]
async fn prompt_delivery_reconciles_identity_withdrawal_races_and_native_resume() {
    use axum::{
        extract::{Path, Query, State},
        http::StatusCode,
        response::IntoResponse,
        routing::{get, patch, post},
    };
    #[derive(Default)]
    struct Native {
        inbox: Vec<serde_json::Value>,
        messages: Vec<serde_json::Value>,
        lose_patch: bool,
        consume_patch: bool,
        consume_delete: bool,
        interrupts: usize,
    }
    type Shared = Arc<std::sync::Mutex<Native>>;
    let native: Shared = Arc::default();
    let mut state = PromptDeliveryState {
        sequence: 1,
        prompt: "same input".into(),
        attachments: vec!["notes.txt".into()],
        command_id: CommandId::new(),
        prompt_request_id: RequestId::new(),
        operation_id: RequestId::new(),
        requested: PromptDelivery::Steer,
        actual: "queue".into(),
        pending: true,
        error: None,
        interrupt_dispatched: false,
    };
    let id = queued_prompt_message_id(state.prompt_request_id);
    let other = queued_prompt_message_id(RequestId::new());
    native.lock().unwrap().inbox = vec![
        json!({"id":id,"type":"user","delivery":"queue","payload":{"text":"same input"}}),
        json!({"id":other,"type":"user","delivery":"queue"}),
    ];
    let app=Router::new()
        .route("/api/session/ses_test/inbox",get(|State(s):State<Shared>|async move{
            Json(json!({"data":s.lock().unwrap().inbox}))
        }))
        .route("/api/session/ses_test/message/{id}",get(|State(s):State<Shared>,Path(id):Path<String>|async move{
            let state=s.lock().unwrap();
            if let Some(message)=state.messages.iter().find(|m|m["id"]==id) {
                Json(json!({"data":message})).into_response()
            }else{StatusCode::NOT_FOUND.into_response()}
        }))
        .route("/api/session/ses_test/inbox/{id}",patch(|State(s):State<Shared>,Path(id):Path<String>,Json(body):Json<serde_json::Value>|async move{
            let mut state=s.lock().unwrap();
            let Some(index)=state.inbox.iter().position(|m|m["id"]==id)else{return StatusCode::NOT_FOUND.into_response()};
            if state.consume_patch {
                state.consume_patch=false;
                let item=state.inbox.remove(index);state.messages.push(item);
                return StatusCode::NOT_FOUND.into_response();
            }
            state.inbox[index]["delivery"]=body["delivery"].clone();
            if std::mem::take(&mut state.lose_patch) {StatusCode::SERVICE_UNAVAILABLE.into_response()}
            else {Json(json!({"data":state.inbox[index]})).into_response()}
        }).delete(|State(s):State<Shared>,Path(id):Path<String>|async move{
            let mut state=s.lock().unwrap();
            if let Some(index)=state.inbox.iter().position(|m|m["id"]==id){
                let item=state.inbox.remove(index);
                if std::mem::take(&mut state.consume_delete){state.messages.push(item);}
            }
            Json(json!({"data":true}))
        }))
        .route("/api/session/ses_test/interrupt",post(|State(s):State<Shared>,Query(query):Query<std::collections::BTreeMap<String,String>>|async move{
            assert_eq!(query.get("resume").map(String::as_str),Some("true"));
            let mut state=s.lock().unwrap();state.interrupts+=1;
            let mut i=0;
            while i<state.inbox.len(){
                if state.inbox[i]["delivery"]=="steer" {let item=state.inbox.remove(i);state.messages.push(item);}
                else {i+=1;}
            }
            Json(json!({"data":{"interrupted":true}}))
        })).with_state(native.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let registration = dir.path().join("registration.json");
    std::fs::write(
        &registration,
        json!({"url":format!("http://{}",listener.local_addr().unwrap()),"password":"test"})
            .to_string(),
    )
    .unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = OpenCodeClient::from_registration(&registration).unwrap();
    native.lock().unwrap().lose_patch = true;
    assert!(reconcile_prompt_delivery(&client, "ses_test", &mut state)
        .await
        .is_err());
    reconcile_prompt_delivery(&client, "ses_test", &mut state)
        .await
        .unwrap();
    assert_eq!(state.actual, "steer");
    assert!(!state.pending);
    assert_eq!(
        native.lock().unwrap().interrupts,
        0,
        "Steering never interrupts model/tools"
    );
    assert_eq!(native.lock().unwrap().inbox[0]["id"], id);
    state.requested = PromptDelivery::Queue;
    state.pending = true;
    reconcile_prompt_delivery(&client, "ses_test", &mut state)
        .await
        .unwrap();
    assert_eq!(state.actual, "queue");
    state.requested = PromptDelivery::Steer;
    state.pending = true;
    native.lock().unwrap().consume_patch = true;
    reconcile_prompt_delivery(&client, "ses_test", &mut state)
        .await
        .unwrap();
    assert_eq!(state.actual, "delivered");
    assert!(state.error.is_some());
    assert_eq!(native.lock().unwrap().messages.len(), 1);
    // A withdrawal racing consumption keeps the existing chat message.
    {
        let mut n = native.lock().unwrap();
        let item = n.messages.pop().unwrap();
        n.inbox.insert(0, item);
        n.consume_delete = true;
    }
    state.requested = PromptDelivery::Cancel;
    state.pending = true;
    reconcile_prompt_delivery(&client, "ses_test", &mut state)
        .await
        .unwrap();
    assert_eq!(state.actual, "delivered");
    assert!(state.error.as_ref().unwrap().contains("withdrawal"));
    assert_eq!(native.lock().unwrap().messages.len(), 1);
    {
        let mut n = native.lock().unwrap();
        let item = n.messages.pop().unwrap();
        n.inbox.insert(0, item);
    }
    state.pending = true;
    state.error = None;
    reconcile_prompt_delivery(&client, "ses_test", &mut state)
        .await
        .unwrap();
    assert_eq!(state.actual, "cancelled");
    assert!(!state.pending);
    assert!(native.lock().unwrap().messages.is_empty());
    // A lost DELETE receipt is reconciled as withdrawn, never re-submitted.
    reconcile_prompt_delivery(&client, "ses_test", &mut state)
        .await
        .unwrap();
    assert_eq!(state.actual, "cancelled");
    state.actual = "preparing".into();
    state.pending = true;
    reconcile_prompt_delivery(&client, "ses_test", &mut state)
        .await
        .unwrap();
    assert_eq!(
        state.actual, "cancelled",
        "Withdrawal before native admission never submits the prompt"
    );
    native
        .lock()
        .unwrap()
        .inbox
        .insert(0, json!({"id":id,"type":"user","delivery":"queue"}));
    state.requested = PromptDelivery::Steer;
    state.pending = true;
    reconcile_prompt_delivery(&client, "ses_test", &mut state)
        .await
        .unwrap();
    client.interrupt_and_resume("ses_test").await.unwrap();
    assert_eq!(native.lock().unwrap().interrupts, 1);
    assert_eq!(
        native.lock().unwrap().inbox[0]["id"],
        other,
        "Normal queue input stays waiting on resume"
    );
    state.interrupt_dispatched = true;
    let restarted: PromptDeliveryState =
        serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
    assert!(restarted.interrupt_dispatched);
    assert_eq!(restarted.operation_id, state.operation_id);
    assert_eq!(queued_prompt_message_id(restarted.prompt_request_id), id);
    assert_eq!(native.lock().unwrap().messages.len(), 1);
    server.abort();
}

#[test]
fn prompt_delivery_withdrawal_blocks_wake_and_interrupt_dispatch_survives_restart() {
    let mut state = PromptDeliveryState {
        sequence: 2,
        prompt: "same input".into(),
        attachments: vec![],
        command_id: CommandId::new(),
        prompt_request_id: RequestId::new(),
        operation_id: RequestId::new(),
        requested: PromptDelivery::Cancel,
        actual: "queue".into(),
        pending: true,
        error: Some("DELETE returned HTTP 503; retrying".into()),
        interrupt_dispatched: false,
    };
    assert!(
        !prompt_delivery_allows_wake(&[state.clone()], 2),
        "Do not automatically execute input while withdrawal retries"
    );
    assert!(
        prompt_delivery_allows_wake(&[state.clone()], 1),
        "A not-yet-admitted withdrawal must reach the admission skip path"
    );
    for actual in ["delivered", "cancelled"] {
        state.actual = actual.into();
        assert!(prompt_delivery_allows_wake(&[state.clone()], 2));
    }
    state.actual = "steer".into();
    state.requested = PromptDelivery::Interrupt;
    assert!(should_dispatch_prompt_interrupt(&state));
    state.interrupt_dispatched = true;
    let restored: PromptDeliveryState =
        serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
    assert!(
        !should_dispatch_prompt_interrupt(&restored),
        "Never interrupt already resumed work again after restart"
    );
    state.interrupt_dispatched = false;
    state.pending = false;
    assert!(
        !should_dispatch_prompt_interrupt(&state),
        "A completed one-shot action never becomes a persistent queue mode"
    );
}

#[test]
fn a_form_reply_cannot_complete_an_intent_with_an_old_or_empty_response() {
    let old = json!({"time":{"created":499,"completed":505}});
    let fresh = json!({"time":{"created":502,"completed":510}});
    assert!(!final_response_follows_form(
        &old,
        "Before the answer",
        Some(500)
    ));
    assert!(!final_response_follows_form(&fresh, " \n", Some(500)));
    assert!(!final_response_follows_form(
        &json!({}),
        "No timestamp",
        Some(500)
    ));
    assert!(final_response_follows_form(
        &fresh,
        "Continued after your answer",
        Some(500)
    ));
    assert!(final_response_follows_form(
        &old,
        "No question in this turn",
        None
    ));
}

#[test]
fn archived_continuation_can_narrow_known_legacy_skill_permissions_only() {
    let mut spec = AgentSpec {
        factory_handoff: false,
        user_prompt: None,
        discussion: false,
        defer_publication: false,
        manual_turn: false,
        repo_skills: Some(vec![]),
        factory_skills: vec![],
        local_mcps: vec![],
        remote_mcps: vec![],
        files: vec![],
        images: vec![],
        role: String::new(),
        review_of: None,
        review_source: None,
        read_only: false,
        continuation: Some(SessionContinuation {
            root_command_id: CommandId::new(),
            previous_command_id: CommandId::new(),
        }),
        prompt: String::new(),
        profile: ExecutionProfile::default(),
    };
    let old = factory_opencode::session_permissions(false, None, &[], &[], true);
    assert!(continuation_permission_upgrade(
        &spec,
        &[],
        &[],
        old.as_ref()
    ));
    assert!(continuation_permission_upgrade(&spec, &[], &[], None));
    let unrelated = json!([{"action":"shell","resource":"*","effect":"allow"}]);
    assert!(!continuation_permission_upgrade(
        &spec,
        &[],
        &[],
        Some(&unrelated)
    ));
    let current = factory_opencode::session_permissions(false, Some(&[]), &[], &[], true);
    assert!(!continuation_permission_upgrade(
        &spec,
        &[],
        &[],
        current.as_ref()
    ));
    spec.factory_handoff = true;
    assert!(continuation_permission_upgrade(
        &spec,
        &[],
        &[],
        current.as_ref()
    ));
    assert!(!continuation_permission_upgrade(
        &spec,
        &[],
        &[],
        Some(&unrelated)
    ));
    spec.factory_handoff = false;
    spec.repo_skills = Some(vec!["new-skill".into()]);
    assert!(!continuation_permission_upgrade(
        &spec,
        &[],
        &[],
        old.as_ref()
    ));
    spec.continuation = None;
    assert!(!continuation_permission_upgrade(&spec, &[], &[], None));
}
