#[test]
fn settled_form_releases_only_its_exact_terminal_tool_without_answering_it() {
    let question = factory_core::ExternalQuestion {
        external_id: "frm_old".into(),
        kind: factory_core::QuestionKind::Form,
        payload: serde_json::json!({"metadata":{"tool":{"id":"call_old","messageID":"msg_old"}}}),
    };
    let message = serde_json::json!({"id":"msg_old","type":"assistant","content":[{
        "type":"tool","id":"call_old","state":{"status":"error","error":{"type":"aborted"}}
    }]});
    assert!(super::settled_form_tool(&question, &message));
    for pointer in [
        "/id",
        "/type",
        "/content/0/type",
        "/content/0/id",
        "/content/0/state/status",
    ] {
        let mut other = message.clone();
        *other.pointer_mut(pointer).unwrap() = serde_json::json!("different");
        assert!(!super::settled_form_tool(&question, &other), "{pointer}");
    }
    for status in ["pending", "running"] {
        let mut other = message.clone();
        other["content"][0]["state"]["status"] = serde_json::json!(status);
        assert!(!super::settled_form_tool(&question, &other));
    }
    for status in ["completed", "error"] {
        let mut settled = message.clone();
        settled["content"][0]["state"] = serde_json::json!({"status":status});
        assert!(super::settled_form_tool(&question, &settled));
    }
    assert!(!super::settled_form_tool(
        &question,
        &serde_json::Value::Null
    ));
    let mut permission = question.clone();
    permission.kind = factory_core::QuestionKind::Permission;
    assert!(!super::settled_form_tool(&permission, &message));
    let mut no_source = question;
    no_source.payload = serde_json::json!({});
    assert!(!super::settled_form_tool(&no_source, &message));
}

use super::*;
use axum::{
    extract::{Request, State},
    response::IntoResponse,
    Json, Router,
};
use serde_json::json;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex,
};
#[derive(Clone)]
struct Fake {
    question: Arc<Mutex<Question>>,
    posts: Arc<AtomicUsize>,
    lost_waiter: bool,
    idle: Arc<AtomicBool>,
    inbox: Arc<Mutex<Option<serde_json::Value>>>,
    images: Vec<PromptImage>,
    completed_message: Arc<Mutex<Option<serde_json::Value>>>,
}
async fn handler(State(fake): State<Fake>, request: Request) -> axum::response::Response {
    let path = request.uri().path().to_string();
    if path.ends_with("/delivery") {
        let bytes = axum::body::to_bytes(request.into_body(), 65536)
            .await
            .unwrap();
        let delivery: AnswerDelivery = serde_json::from_slice(&bytes).unwrap();
        let mut q = fake.question.lock().unwrap();
        q.state = delivery.state;
        return Json(q.clone()).into_response();
    }
    let q = fake.question.lock().unwrap().clone();
    if path.ends_with("/questions") {
        return Json(vec![RunnerQuestion {
            question: q,
            answer_images: fake.images.clone(),
        }])
        .into_response();
    }
    if path.ends_with("/reply") {
        if !fake.images.is_empty() {
            assert_eq!(
                path,
                format!(
                    "/api/session/{}/form/{}/reply",
                    q.session_id, q.external.external_id
                )
            );
            assert!(
                fake.inbox.lock().unwrap().is_some(),
                "Images must be admitted before the form is released"
            );
            let bytes = axum::body::to_bytes(request.into_body(), 65536)
                .await
                .unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
                json!({"answer":q.answer})
            );
        }
        fake.posts.fetch_add(1, Ordering::SeqCst);
        // Simulate acceptance followed by an unconfirmed HTTP response.
        return axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    if path.ends_with("/prompt") {
        assert_eq!(path, format!("/api/session/{}/prompt", q.session_id));
        fake.posts.fetch_add(1, Ordering::SeqCst);
        let bytes = axum::body::to_bytes(request.into_body(), 65536)
            .await
            .unwrap();
        let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let text = payload["text"].as_str().unwrap();
        let id = queued_prompt_message_id(q.answer_request.unwrap());
        if fake.lost_waiter {
            assert_eq!(payload["id"], id);
            assert_eq!(payload["delivery"], "queue");
            assert!(text.contains("known"));
            assert!(text.contains("Question and user answer"));
        } else {
            assert_eq!(payload["id"], format!("{id}_images"));
            assert_eq!(payload["delivery"], "steer");
            assert_eq!(text, FORM_IMAGES_TEXT);
        }
        if let Some(image) = fake.images.first() {
            assert_eq!(
                payload["files"],
                json!([{"uri":image.uri(), "name":image.name}])
            );
        }
        *fake.inbox.lock().unwrap() = Some(json!({
            "id": payload["id"], "type": "user", "delivery":payload["delivery"], "payload": payload
        }));
        return axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    if path.ends_with("/inbox") {
        return Json(
            json!({"data":fake.inbox.lock().unwrap().iter().cloned().collect::<Vec<_>>()}),
        )
        .into_response();
    }
    if path == "/api/session/active" {
        return Json(if fake.lost_waiter || fake.idle.load(Ordering::SeqCst) {
            json!({"data":{}})
        } else {
            json!({"data":{q.session_id:{"type":"running"}}})
        })
        .into_response();
    }
    if path.ends_with("/form") || path.ends_with("/permission") {
        if fake.lost_waiter {
            return Json(json!({"data":[]})).into_response();
        }
        return Json(json!({"data":[q.external.payload]})).into_response();
    }
    if path.contains("/message/") {
        if let Some(message) = fake.completed_message.lock().unwrap().clone() {
            if path.ends_with(&format!("/message/{}", message["id"].as_str().unwrap())) {
                return Json(json!({"data":message})).into_response();
            }
        }
    }
    if fake.lost_waiter || path.contains("/message/") {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    }
    let mut detail = q.external.payload;
    detail["state"] = if fake.posts.load(Ordering::SeqCst) > 0 || q.state == QuestionState::Unknown
    {
        json!({"status":"answered","answer":q.answer})
    } else {
        json!({"status":"pending"})
    };
    Json(json!({"data":detail})).into_response()
}

#[tokio::test(flavor = "multi_thread")]
async fn lost_reply_confirmation_is_reconciled_after_restart_without_a_second_post() {
    reply_recovery(false, QuestionKind::Form, false, false, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_matching_saved_form_answer_is_confirmed_without_a_local_receipt() {
    reply_recovery(false, QuestionKind::Form, true, false, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_form_lost_with_opencode_waits_for_the_user_and_resumes_once_in_the_same_session() {
    reply_recovery(true, QuestionKind::Form, false, true, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_vanished_permission_never_turns_into_a_queued_user_grant() {
    reply_recovery(true, QuestionKind::Permission, false, false, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unsent_permission_retries_when_the_exact_native_waiter_becomes_active() {
    reply_recovery(false, QuestionKind::Permission, false, false, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn form_images_are_steered_once_before_sending_the_native_answer() {
    reply_recovery(false, QuestionKind::Form, false, true, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn completed_handoff_recovers_lost_permission_reply_after_restart_without_replaying_it() {
    reply_recovery(true, QuestionKind::Permission, false, false, true).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn completed_handoff_recovers_without_a_local_reply_receipt() {
    reply_recovery(true, QuestionKind::Permission, true, false, true).await;
}

async fn reply_recovery(
    lost_waiter: bool,
    kind: QuestionKind,
    without_receipt: bool,
    with_images: bool,
    handoff: bool,
) {
    let dir = tempfile::tempdir().unwrap();
    let runner = RunnerId::new();
    let command_id = CommandId::new();
    let session = agent_session_id(command_id);
    let answer_request = RequestId::new();
    let mut question = Question {
        observed_unix_ms: None,
        orchestration_note: String::new(),
        id: QuestionId::new(),
        command_id,
        session_id: session.clone(),
        update_seq: Revision(2),
        state: QuestionState::AnswerQueued,
        external: ExternalQuestion {
            external_id: "form_test".into(),
            kind,
            payload: json!({"id":"form_test","sessionID":session,"title":"test","fields":[]}),
        },
        answer: Some(json!({"token":"known"})),
        answer_request: Some(answer_request),
    };
    if handoff {
        question.external.payload = json!({"id":"form_test","sessionID":session,
            "action":FACTORY_HANDOFF_ACTION,"source":{"type":"tool","messageID":"msg_handoff","id":"call_handoff"},
            "resources":["call_handoff"],"metadata":{"factory_handoff":{}}});
        question.answer = Some(json!({"decision":"once"}));
    }
    if lost_waiter && kind == QuestionKind::Form {
        question.external.payload["metadata"] =
            json!({"tool":{"id":"call_form","messageID":"msg_form"}});
    }
    let fake = Fake {
        question: Arc::new(Mutex::new(question.clone())),
        posts: Arc::new(AtomicUsize::new(0)),
        lost_waiter,
        idle: Arc::new(AtomicBool::new(false)),
        inbox: Arc::new(Mutex::new(None)),
        completed_message: Arc::new(Mutex::new(None)),
        images: if with_images {
            vec![PromptImage::from_bytes("sample.png".into(), b"\x89PNG\r\n\x1a\n").unwrap()]
        } else {
            Vec::new()
        },
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new().fallback(handler).with_state(fake.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let reg = dir.path().join("registration.json");
    std::fs::write(
        &reg,
        serde_json::to_vec(&json!({"url":endpoint,"password":"test"})).unwrap(),
    )
    .unwrap();
    let args = Args {
        no_intents: false,
        instance_id: None,
        control_file: None,
        open_session: None,
        fetch_repository: None,
        session_readiness: false,
        inspect_model: None,
        publish_review: None,
        hosting_config: None,
        archive_source_root: Vec::new(),
        rescan_archive_files: None,
        watch_publications: None,
        publish_result: None,
        record_integrated_snapshot: None,
        review_image: None,
        review_docker_socket: "/var/run/docker.sock".into(),
        containment: None,
        server: endpoint.clone(),
        id: runner,
        name: "test".into(),
        location: crate::Location::Local,
        opencode_registration: Some(reg),
        managed_opencode: None,
        replace_managed_opencode: false,
        journal: None,
        repositories: None,
        workspace_root: None,
    };
    let command = RunnerCommand {
        intent_key: None,
        id: command_id,
        stream_id: StreamId::new(),
        runner_id: runner,
        ownership_epoch: 1,
        kind: CommandKind::RunAgent,
        state: CommandState::Accepted,
        result: None,
        workspace_spec: None,
        agent_spec: None,
        agent_progress: None,
        created_unix_ms: 1,
    };
    let path = dir.path().join("journal.db");
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    let mut record = journal.receive(command.clone()).unwrap();
    record.agent=Some(serde_json::from_value(json!({"workspace":{"path":"/work","branch":"test","base_commit":"a".repeat(40)},"endpoint":endpoint,"session_attempted":true,"prompt_attempted":true})).unwrap());
    record.question_snapshot = Some(vec![question.external.clone()]);
    let client = FactoryClient::new(&endpoint, "test-only-credential-0123456789abcdef").unwrap();
    let registration = RegistrationId::new();
    if lost_waiter && kind == QuestionKind::Form {
        journal.save(&record).unwrap();
        let retained = journal.record(command_id).unwrap().unwrap();
        let api = OpenCodeClient::from_registration(args.opencode_registration.as_ref().unwrap())
            .unwrap();
        for status in [None, Some("running"), Some("completed"), Some("error")] {
            *fake.completed_message.lock().unwrap() = status.map(|status| {
                json!({"id":"msg_form","type":"assistant","content":[{
                    "type":"tool","id":"call_form","state":{"status":status}}]})
            });
            let mut waiting = Vec::new();
            retain_waiting_questions(&retained, &api, &mut waiting)
                .await
                .unwrap();
            assert_eq!(
                waiting.len(),
                usize::from(!matches!(status, Some("completed" | "error"))),
                "Only the exact terminal tool releases a retained waiter: {status:?}"
            );
            assert!(
                retained.replies.is_empty(),
                "Settling a waiter must not manufacture a reply"
            );
            assert_eq!(fake.posts.load(Ordering::SeqCst), 0);
        }
        *fake.completed_message.lock().unwrap() = None;
    }
    if handoff {
        let api = OpenCodeClient::from_registration(args.opencode_registration.as_ref().unwrap())
            .unwrap();
        crate::lifecycle::scope(async {
            let (_stop, stopped) = tokio::sync::oneshot::channel::<()>();
            let (entered, started) = tokio::sync::oneshot::channel();
            crate::spawn_maintenance(move || {
                tokio::runtime::Handle::current().block_on(async {
                    let timer = tokio::time::sleep(std::time::Duration::from_secs(3600));
                    tokio::pin!(timer);
                    std::future::poll_fn(|cx| {
                        use std::future::Future;
                        assert!(timer.as_mut().poll(cx).is_pending());
                        std::task::Poll::Ready(())
                    })
                    .await;
                    entered.send(()).unwrap();
                    tokio::select! { _ = stopped => (), _ = timer => () }
                });
            });
            started.await.unwrap();
            if without_receipt {
                fake.question.lock().unwrap().state = QuestionState::Unknown;
            } else {
                process(&client, &journal, &mut record, &args, registration).await?;
            }
            journal.save(&record)?;
            // End a cycle with a live timer between native handoff and
            // its durable completion receipt; recovery must not replay it.
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(
            fake.question.lock().unwrap().state,
            if without_receipt {
                QuestionState::Unknown
            } else {
                QuestionState::AnswerQueued
            }
        );
        assert_eq!(fake.posts.load(Ordering::SeqCst), 0);
        // No pending native permission, no active turn: only this exact
        // completed source call can settle the persisted handoff receipt.
        let message = json!({"id":"msg_handoff","type":"assistant","content":[{
            "type":"tool","id":"call_handoff","name":FACTORY_HANDOFF_ACTION,
            "state":{"status":"completed","input":{}}}]});
        *fake.completed_message.lock().unwrap() = Some(message.clone());
        assert!(confirmed_answer(&api, &question).await);
        for pointer in [
            "/content/0/state/status",
            "/content/0/name",
            "/content/0/id",
            "/id",
            "/type",
        ] {
            let mut wrong = message.clone();
            *wrong.pointer_mut(pointer).unwrap() = json!("different");
            *fake.completed_message.lock().unwrap() = Some(wrong);
            assert!(!confirmed_answer(&api, &question).await, "{pointer}");
        }
        *fake.completed_message.lock().unwrap() = Some(message);
        for pointer in [
            "/action",
            "/source/type",
            "/source/id",
            "/source/messageID",
            "/sessionID",
            "/id",
            "/resources/0",
            "/metadata/factory_handoff",
        ] {
            let mut wrong = question.clone();
            *wrong.external.payload.pointer_mut(pointer).unwrap() = json!("different");
            assert!(!confirmed_answer(&api, &wrong).await, "{pointer}");
        }
        let mut denied = question.clone();
        denied.answer = Some(json!({"decision":"reject"}));
        assert!(!confirmed_answer(&api, &denied).await);
        if without_receipt {
            record.question_snapshot = Some(vec![]);
        }
        journal.save(&record).unwrap();
        drop(journal);
        let journal = Journal::open(&path, &endpoint, runner).unwrap();
        let mut record = journal.receive(command).unwrap();
        let agent = record.agent.as_ref().unwrap();
        assert!(agent.session_attempted && agent.prompt_attempted);
        assert_eq!(record.command.session_id(), session);
        process(&client, &journal, &mut record, &args, registration)
            .await
            .unwrap();
        assert_eq!(fake.question.lock().unwrap().state, QuestionState::Answered);
        assert_eq!(
            record.replies[&answer_request].state,
            Some(QuestionState::Answered)
        );
        let mut waiting = Vec::new();
        retain_waiting_questions(&record, &api, &mut waiting)
            .await
            .unwrap();
        assert!(
            waiting.is_empty(),
            "Completed handoff must release the snapshot/Review path"
        );
        process(&client, &journal, &mut record, &args, registration)
            .await
            .unwrap();
        assert_eq!(
            fake.posts.load(Ordering::SeqCst),
            0,
            "Never re-grant or replay the handoff"
        );
        server.abort();
        return;
    }
    if without_receipt {
        let mut stored = fake.question.lock().unwrap();
        stored.state = QuestionState::Unknown;
        stored.answer = Some(json!({"token":"different"}));
        drop(stored);
        let api = OpenCodeClient::from_registration(args.opencode_registration.as_ref().unwrap())
            .unwrap();
        assert!(!confirmed_form_answer(&api, &question).await);
        fake.question.lock().unwrap().answer = question.answer.clone();
        record.question_snapshot = Some(vec![]);
        process(&client, &journal, &mut record, &args, registration)
            .await
            .unwrap();
        assert_eq!(fake.question.lock().unwrap().state, QuestionState::Answered);
        assert_eq!(fake.posts.load(Ordering::SeqCst), 0);
        server.abort();
        return;
    }
    if lost_waiter {
        {
            let mut pending = fake.question.lock().unwrap();
            pending.state = QuestionState::Pending;
            pending.answer = None;
            pending.answer_request = None;
        }
        for _ in 0..3 {
            process(&client, &journal, &mut record, &args, registration)
                .await
                .unwrap();
            assert!(record.replies.is_empty());
            assert_eq!(
                fake.posts.load(Ordering::SeqCst),
                0,
                "A lost native waiter cannot invent a user answer"
            );
        }
        *fake.question.lock().unwrap() = question;
    }
    if !lost_waiter && !without_receipt {
        fake.idle.store(true, Ordering::SeqCst);
        for _ in 0..2 {
            process(&client, &journal, &mut record, &args, registration)
                .await
                .unwrap();
            assert!(
                record.replies.is_empty(),
                "An unsent answer must remain retryable"
            );
            assert_eq!(fake.posts.load(Ordering::SeqCst), 0);
            assert_eq!(
                fake.question.lock().unwrap().state,
                QuestionState::AnswerQueued
            );
        }
        fake.idle.store(false, Ordering::SeqCst);
    }
    if with_images && !lost_waiter {
        assert!(process(&client, &journal, &mut record, &args, registration)
            .await
            .is_err());
        assert_eq!(fake.posts.load(Ordering::SeqCst), 1);
        assert!(
            record.replies.is_empty(),
            "Do not reply when admission is uncertain"
        );
    }
    process(&client, &journal, &mut record, &args, registration)
        .await
        .unwrap();
    assert_eq!(
        fake.question.lock().unwrap().state,
        if lost_waiter && kind == QuestionKind::Permission {
            QuestionState::AnswerQueued
        } else {
            QuestionState::Unknown
        }
    );
    assert!(!recently_answered(&record));
    if kind == QuestionKind::Permission {
        for _ in 0..2 {
            process(&client, &journal, &mut record, &args, registration)
                .await
                .unwrap();
        }
        assert_eq!(fake.posts.load(Ordering::SeqCst), usize::from(!lost_waiter));
        assert!(last_form_reply_boundary(&record).is_none());
        server.abort();
        return;
    }
    let boundary = last_form_reply_boundary(&record).unwrap();
    let expected_posts = if with_images && !lost_waiter { 2 } else { 1 };
    assert_eq!(fake.posts.load(Ordering::SeqCst), expected_posts);
    let earlier: RequestId = "00000000-0000-0000-0000-000000000001".parse().unwrap();
    let mut unconfirmable = record.replies[&answer_request].clone();
    unconfirmable.question.external.kind = QuestionKind::Permission;
    unconfirmable.question.answer_request = Some(earlier);
    unconfirmable.continuation_prompt = None;
    record.replies.insert(earlier, unconfirmable);
    journal.save(&record).unwrap();
    drop(journal);
    let journal = Journal::open(&path, &endpoint, runner).unwrap();
    let mut record = journal.receive(command).unwrap();
    process(&client, &journal, &mut record, &args, registration)
        .await
        .unwrap();
    assert_eq!(fake.question.lock().unwrap().state, QuestionState::Answered);
    assert_eq!(record.replies[&earlier].state, Some(QuestionState::Unknown));
    let receipt = &record.replies[&answer_request];
    let confirmed_at = receipt.answered_at_ms.unwrap();
    assert!(receipt.is_recently_answered(confirmed_at));
    assert_eq!(last_form_reply_boundary(&record), Some(boundary));
    assert!(!receipt.is_recently_answered(confirmed_at + 5_000));
    assert_eq!(fake.posts.load(Ordering::SeqCst), expected_posts);
    server.abort();
}
