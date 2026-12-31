use super::*;
use axum::{body::Body, response::Response, routing::get, Json, Router};
use serde_json::json;

impl Fragments {
    fn overlay(self, messages: &mut [Value]) {
        self.overlay_snapshot().overlay(messages);
    }
}

#[test]
fn service_activity_ignores_views_keepalives_and_unrelated_provider_status() {
    for kind in [
        "server.heartbeat",
        "server.connected",
        "session.viewed",
        "mcp.status.changed",
        "provider.updated",
        "session.text.delta",
        "session.reasoning.delta",
    ] {
        assert!(!activity_event(&json!({"type":kind})), "{kind}");
    }
    for kind in [
        "session.created",
        "session.step.started",
        "session.deleted",
        "message.updated",
        "statistics.updated",
    ] {
        assert!(activity_event(&json!({"type":kind})), "{kind}");
    }
}

#[tokio::test]
async fn service_activity_reads_only_the_existing_feed_without_discovering_session_history() {
    let frames="data: {\"type\":\"server.connected\"}\n\ndata: {\"type\":\"server.heartbeat\"}\n\ndata: {\"type\":\"session.viewed\"}\n\ndata: {\"type\":\"session.updated\",\"data\":{\"sessionID\":\"some-session\"}}\n\n";
    let router = Router::new().route(
        "/api/event",
        get(move || async move {
            Response::builder()
                .header("Content-Type", "text/event-stream")
                .body(Body::from(frames))
                .unwrap()
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let state = Mutex::new(Fragments::default());
    state.lock().unwrap().family.insert("some-session".into());
    state.lock().unwrap().activity_dirty = Some(Default::default());
    let mut ready = None;
    let request = reqwest::Client::new().get(format!("{endpoint}/api/event"));
    let native = OpenCodeClient::from_credentials(endpoint, "test-password".into()).unwrap();
    read_feed(request, "", &state, &mut ready, Some(&native))
        .await
        .unwrap();
    assert_eq!(
        state
            .lock()
            .unwrap()
            .changes
            .published
            .load(Ordering::Acquire),
        2
    );
    assert_eq!(
        state.lock().unwrap().activity_dirty.as_ref().unwrap(),
        &std::collections::BTreeSet::from(["some-session".to_owned()])
    );
    server.abort();
}

#[test]
fn native_shell_exit_wakes_its_owner_only_even_across_message_changes() {
    let mut root = Fragments::default();
    let mut other = Fragments::default();
    let mut service = Fragments {
        family: ["root".to_owned(), "other".to_owned()].into(),
        activity_dirty: Some(Default::default()),
        ..Fragments::default()
    };
    let created = json!({"type":"shell.created","data":{"info":{"id":"sh1","metadata":{"sessionID":"root"}}}});
    let exited = json!({"type":"shell.exited","data":{"id":"sh1","status":"exited"}});
    for frame in [&created, &exited] {
        assert!(activity_event(frame));
        root.apply("root", frame);
        other.apply("other", frame);
        service.apply("", frame);
        assert_eq!(
            service
                .activity_dirty
                .as_mut()
                .unwrap()
                .pop_first()
                .as_deref(),
            Some("root")
        );
        assert!(service.activity_dirty.as_ref().unwrap().is_empty());
        if frame == &created {
            root.apply("root", &event("session.step.started", "root", "m", 0, ""));
        }
    }
    assert_eq!(root.changes.execution.load(Ordering::Acquire), 0);
    assert_eq!(other.changes.published.load(Ordering::Acquire), 0);
    assert!(root.running_shells.is_empty());
}

#[test]
fn durable_statistics_wake_only_the_measurement_cursor() {
    let mut service = Fragments {
        family: ["root".to_owned()].into(),
        activity_dirty: Some(Default::default()),
        ..Fragments::default()
    };
    let mut turn = Fragments::default();
    for kind in [
        "rpc.yoloforge.statistics",
        "session.usage.recorded",
        "statistics.updated",
    ] {
        let frame = json!({"type":kind,"data":{"sessionID":"root"}});
        assert!(activity_event(&frame));
        service.apply("", &frame);
        turn.apply("root", &frame);
    }
    assert_eq!(turn.changes.published.load(Ordering::Acquire), 0);
    assert!(service.activity_dirty.unwrap().is_empty());
    assert_eq!(service.statistics_dirty, ["root".to_owned()].into());
    assert!(service.changes.published.load(Ordering::Acquire) > 0);
}

#[test]
fn activity_marks_only_changed_sessions_and_the_parent_of_a_new_child() {
    let mut state = Fragments {
        family: std::collections::BTreeSet::from(["root".into(), "other".into()]),
        activity_dirty: Some(Default::default()),
        ..Fragments::default()
    };
    state.apply(
        "",
        &json!({"type":"session.status","data":{"sessionID":"root"}}),
    );
    assert_eq!(
        state.activity_dirty.take().unwrap(),
        std::collections::BTreeSet::from(["root".into()])
    );
    state.activity_dirty = Some(Default::default());
    state.apply(
        "",
        &json!({"type":"session.created","data":{"sessionID":"child","parentID":"root"}}),
    );
    assert_eq!(
        state.activity_dirty.take().unwrap(),
        std::collections::BTreeSet::from(["root".into(), "child".into()])
    );
    state.activity_dirty = Some(Default::default());
    state.apply(
        "",
        &json!({"type":"session.status","data":{"sessionID":"unrelated"}}),
    );
    assert!(state.activity_dirty.unwrap().is_empty());
}

#[test]
fn every_text_update_is_published_without_a_timer_or_execution_boundary() {
    let changes = Changes::default();
    for revision in 1..=103 {
        changes.changed();
        assert_eq!(changes.published.load(Ordering::Acquire), revision);
    }
}

#[tokio::test]
async fn text_fragments_wake_delivery_without_restarting_execution() {
    let state = Arc::new(Mutex::new(Fragments::default()));
    let live = LiveOutput {
        endpoint: String::new(),
        session: "root".into(),
        state: state.clone(),
        task: tokio::spawn(std::future::pending()),
    };
    for kind in [
        "session.text.started",
        "session.text.delta",
        "session.text.ended",
        "session.reasoning.started",
        "session.reasoning.delta",
        "session.reasoning.ended",
    ] {
        state
            .lock()
            .unwrap()
            .apply("root", &event(kind, "root", "msg", 1, "abc"));
    }
    assert_eq!(live.revisions(), (6, 0));
    for kind in [
        "form.created",
        "permission.asked",
        "session.status",
        "session.idle",
    ] {
        state
            .lock()
            .unwrap()
            .apply("root", &event(kind, "root", "msg", 1, ""));
    }
    state.lock().unwrap().apply(
        "root",
        &event("session.text.delta", "root", "msg", 1, "xyz"),
    );
    assert_eq!(live.revisions(), (11, 4));
}

#[tokio::test]
async fn tool_stream_and_child_tokens_do_not_repeat_parent_control_reads() {
    let state = Arc::new(Mutex::new(Fragments::default()));
    let live = LiveOutput {
        endpoint: String::new(),
        session: "root".into(),
        state: state.clone(),
        task: tokio::spawn(std::future::pending()),
    };
    state.lock().unwrap().family.insert("child".into());
    for kind in [
        "session.tool.input.started",
        "session.tool.input.ended",
        "session.tool.called",
        "session.tool.progress",
        "session.tool.success",
        "session.tool.failed",
        "session.text.delta",
    ] {
        state
            .lock()
            .unwrap()
            .apply("root", &event(kind, "child", "m", 1, "abc"));
        state
            .lock()
            .unwrap()
            .apply("root", &event(kind, "root", "m", 1, "abc"));
    }
    assert_eq!(live.revisions(), (7, 0));
    for kind in [
        "permission.asked",
        "form.created",
        "session.execution.succeeded",
    ] {
        state
            .lock()
            .unwrap()
            .apply("root", &event(kind, "child", "m", 1, ""));
    }
    assert_eq!(live.revisions(), (10, 3));
}

#[tokio::test]
async fn catalog_updates_only_wake_admission_and_step_progress_only_wakes_output() {
    let state = Arc::new(Mutex::new(Fragments::default()));
    let live = LiveOutput {
        endpoint: String::new(),
        session: "root".into(),
        state: state.clone(),
        task: tokio::spawn(std::future::pending()),
    };
    for kind in [
        "config.updated",
        "provider.updated",
        "model.updated",
        "mcp.status.changed",
    ] {
        state.lock().unwrap().apply("root", &json!({"type":kind}));
    }
    state
        .lock()
        .unwrap()
        .apply("root", &event("shell.exited", "other", "msg", 0, ""));
    assert_eq!(live.revisions(), (0, 0));
    live.watch_catalog(true);
    for kind in [
        "session.step.started",
        "session.step.first-token",
        "session.usage.updated",
        "session.step.streamed",
        "session.step.ended",
    ] {
        state
            .lock()
            .unwrap()
            .apply("root", &event(kind, "root", "msg", 0, ""));
    }
    assert_eq!(live.revisions(), (5, 0));
    state
        .lock()
        .unwrap()
        .apply("root", &json!({"type":"skill.updated"}));
    live.watch_catalog(false);
    state
        .lock()
        .unwrap()
        .apply("root", &json!({"type":"provider.updated"}));
    assert_eq!(live.revisions(), (6, 1));
    for kind in [
        "session.execution.started",
        "session.execution.succeeded",
        "session.execution.failed",
        "session.inbox.delivered",
        "session.execution.interrupted",
    ] {
        state
            .lock()
            .unwrap()
            .apply("root", &event(kind, "root", "msg", 0, ""));
    }
    assert_eq!(live.revisions(), (11, 6));
}

#[tokio::test]
async fn native_changes_are_session_scoped_include_children_and_preserve_processing_revisions() {
    let state = Arc::new(Mutex::new(Fragments::default()));
    let live = LiveOutput {
        endpoint: String::new(),
        session: "root".into(),
        state: state.clone(),
        task: tokio::spawn(std::future::pending()),
    };
    let wakeup = Arc::new(Notify::new());
    live.wake_on_change(&wakeup);
    let before = live.revision();
    state.lock().unwrap().apply(
        "root",
        &json!({"type":"session.status","data":{"sessionID":"other"}}),
    );
    assert_eq!(live.revision(), before);
    state.lock().unwrap().apply(
        "root",
        &json!({"type":"session.viewed","data":{"sessionID":"root"}}),
    );
    assert_eq!(
        live.revision(),
        before,
        "A UI view is not new execution work"
    );
    state.lock().unwrap().apply(
        "root",
        &json!({"type":"session.created","data":{"sessionID":"child","parentID":"root"}}),
    );
    assert!(live.revision() > before);
    tokio::time::timeout(Duration::from_millis(50), wakeup.notified())
        .await
        .unwrap();
    let processing = live.revision();
    state.lock().unwrap().apply(
        "root",
        &json!({"type":"form.created","data":{"form":{"sessionID":"child"}}}),
    );
    assert!(
        live.revision() > processing,
        "A child event arriving during a pass must survive its acknowledgement"
    );
    let revision = live.revision();
    state.lock().unwrap().apply(
        "root",
        &json!({"type":"session.step.started",
        "data":{"sessionID":"root","assistantMessageID":"message-1"}}),
    );
    state.lock().unwrap().apply(
        "root",
        &json!({"type":"session.step.started",
        "data":{"sessionID":"root","assistantMessageID":"message-2"}}),
    );
    assert!(
        live.revision() > revision,
        "Starting a text block must not replace the wakeup/revision owner"
    );
    assert!(state.lock().unwrap().family.contains("child"));
}

fn event(kind: &str, session: &str, id: &str, ordinal: u64, delta: &str) -> Value {
    json!({"type":kind,"data":{"sessionID":session,"assistantMessageID":id,"ordinal":ordinal,"delta":delta}})
}

#[test]
fn live_fragments_extend_native_prefix_without_replacing_authoritative_text() {
    let mut state = Fragments::default();
    for (kind, delta) in [
        ("step.started", ""),
        ("text.started", ""),
        ("text.delta", "D"),
        ("text.delta", "atenbankfreie Tests verwenden.\n\n"),
        (
            "text.delta",
            "[Folge-Intent erstellen](yoloforge://direct/follow-up)",
        ),
    ] {
        state.apply(
            "ses_live",
            &event(&format!("session.{kind}"), "ses_live", "msg_a", 0, delta),
        );
    }
    let text = state.text.value.clone();
    for (native, expected) in [
        ("", text.as_str()),
        ("D", text.as_str()),
        ("Datenbankfreie", text.as_str()),
        ("Datenbankfreie Tests verwenden.\n\n[", text.as_str()),
        ("Different native text", "Different native text"),
        (
            "Datenbankfreie Tests verwenden.\n\n[Longer native text",
            "Datenbankfreie Tests verwenden.\n\n[Longer native text",
        ),
    ] {
        let mut messages = vec![json!({"id":"msg_a","type":"assistant",
            "content":[{"type":"text","text":native}]})];
        state.clone().overlay(&mut messages);
        assert_eq!(messages[0]["content"][0]["text"], expected);
    }
    let mut completed = vec![json!({"id":"msg_a","type":"assistant","finish":"stop",
        "time":{"completed":12},"content":[{"type":"text","text":"D"}]})];
    state.clone().overlay(&mut completed);
    assert_eq!(completed[0]["content"][0]["text"], "D");
    state.apply(
        "ses_live",
        &event("session.text.ended", "ses_live", "msg_a", 0, ""),
    );
    let mut ended =
        vec![json!({"id":"msg_a","type":"assistant","content":[{"type":"text","text":"D"}]})];
    state.overlay(&mut ended);
    assert_eq!(ended[0]["content"][0]["text"], text);
    assert!(
        ended[0]["finish"].is_null(),
        "streaming text must not invent completion"
    );
}

#[test]
fn live_fragments_do_not_replace_later_parts_or_completed_messages() {
    let mut state = Fragments::default();
    for (kind, ordinal, delta) in [
        ("step.started", 0, ""),
        ("text.started", 0, ""),
        ("text.delta", 0, "Erster"),
    ] {
        state.apply(
            "ses_live",
            &event(
                &format!("session.{kind}"),
                "ses_live",
                "msg_a",
                ordinal,
                delta,
            ),
        );
    }
    let projected = json!({"id":"msg_a","type":"assistant","content":[{"type":"text","text":""}]});
    let mut messages = vec![projected.clone()];
    state.clone().overlay(&mut messages);
    assert_eq!(messages[0]["content"][0]["text"], "Erster");

    messages[0]["content"] =
        json!([{"type":"text","text":"Erster Satz"},{"type":"text","text":""}]);
    state.clone().overlay(&mut messages);
    assert_eq!(messages[0]["content"][1]["text"], "");
    state.apply(
        "ses_live",
        &event("session.text.started", "ses_live", "msg_a", 1, ""),
    );
    state.apply(
        "ses_live",
        &event("session.text.delta", "ses_other", "msg_a", 1, "fremd"),
    );
    state.apply(
        "ses_live",
        &event("session.text.delta", "ses_live", "msg_a", 0, "alter Block"),
    );
    state.apply(
        "ses_live",
        &event("session.text.delta", "ses_live", "msg_a", 1, "Zweiter"),
    );
    state.clone().overlay(&mut messages);
    assert_eq!(messages[0]["content"][1]["text"], "Zweiter");

    messages[0] = projected;
    messages[0]["time"] = json!({"completed":12});
    state.overlay(&mut messages);
    assert_eq!(messages[0]["content"][0]["text"], "");
}

#[tokio::test]
async fn live_output_uses_deltas_received_during_native_history_read() {
    let state = Arc::new(Mutex::new(Fragments::default()));
    for kind in ["step.started", "text.started"] {
        state.lock().unwrap().apply(
            "ses_live",
            &event(&format!("session.{kind}"), "ses_live", "msg_live", 0, ""),
        );
    }
    state.lock().unwrap().apply(
        "ses_live",
        &event("session.text.delta", "ses_live", "msg_live", 0, "D"),
    );
    let during_read = state.clone();
    let router = Router::new().route("/api/session/ses_live/message", get(move || {
        during_read.lock().unwrap().apply("ses_live", &event("session.text.delta",
            "ses_live", "msg_live", 0, "atenbankfreie Tests verwenden."));
        async { Json(json!({"data":[{"id":"msg_live","type":"assistant",
            "content":[{"type":"text","text":"D"}]}],"positions":{"msg_live":7},"cursor":{"next":null}})) }
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client =
        OpenCodeClient::from_credentials(endpoint.clone(), "test-password".into()).unwrap();
    let live = LiveOutput {
        endpoint,
        session: "ses_live".into(),
        state,
        task: tokio::spawn(async {}),
    };
    let messages = live.page(&client, "ses_live").await.unwrap();
    assert_eq!(
        messages[0]["content"][0]["text"],
        "Datenbankfreie Tests verwenden."
    );
    server.abort();
}

#[tokio::test]
async fn text_deltas_extend_the_cached_projection_without_repeated_history_requests() {
    let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = reads.clone();
    let router=Router::new().route("/api/session/ses_live/message",get(move || {
        counted.fetch_add(1,Ordering::Relaxed);
        async {Json(json!({"data":[{"id":"msg_live","type":"assistant",
            "content":[{"type":"text","text":""}]}],"positions":{"msg_live":7},"cursor":{"next":null}}))}
    }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let client = OpenCodeClient::from_credentials(endpoint.clone(), "test".into()).unwrap();
    let state = Arc::new(Mutex::new(Fragments::default()));
    for kind in ["session.step.started", "session.text.started"] {
        state
            .lock()
            .unwrap()
            .apply("ses_live", &event(kind, "ses_live", "msg_live", 0, ""));
    }
    let live = LiveOutput {
        endpoint,
        session: "ses_live".into(),
        state: state.clone(),
        task: tokio::spawn(std::future::pending()),
    };
    live.page(&client, "ses_live").await.unwrap();
    let mut expected = String::new();
    for delta in ["H", "a", "l", "l", "o", " ✓"] {
        expected.push_str(delta);
        let revision = live.revision();
        state.lock().unwrap().apply(
            "ses_live",
            &event("session.text.delta", "ses_live", "msg_live", 0, delta),
        );
        assert!(
            live.revision() > revision,
            "Every delta is visible immediately"
        );
        let page = live.page(&client, "ses_live").await.unwrap();
        assert_eq!(page[0]["content"][0]["text"], expected);
        assert_eq!(
            reads.load(Ordering::Relaxed),
            1,
            "Deltas must not poll native history"
        );
    }
    state.lock().unwrap().apply(
        "ses_live",
        &event("session.text.ended", "ses_live", "msg_live", 0, ""),
    );
    live.page(&client, "ses_live").await.unwrap();
    assert_eq!(
        reads.load(Ordering::Relaxed),
        2,
        "A native boundary reconciles the authoritative projection"
    );
    server.abort();
}

#[tokio::test]
async fn live_output_samples_partial_text_and_running_tools_before_final_scan() {
    let frames = format!(
        ": heartbeat\r\n\r\n{}",
        [
            json!({"type":"server.connected"}),
            event("session.step.started", "ses_live", "msg_live", 0, ""),
            event("session.text.started", "ses_live", "msg_live", 0, ""),
            event("session.text.delta", "ses_live", "msg_live", 0, "Zwischen"),
            event("session.text.delta", "ses_live", "msg_live", 0, "stand ✓"),
        ]
        .into_iter()
        .map(|event| format!("data: {event}\r\n\r\n"))
        .collect::<String>()
    );
    let native_message = json!({"id":"msg_live","type":"assistant","time":{"created":1},"content":[
        {"type":"text","text":""},
        {"type":"tool","id":"call_1","name":"read","time":{"created":1},"state":{"status":"running","input":{"path":"README.md"}}}
    ]});
    let mock = Router::new()
        .route(
            "/api/event",
            get(move || {
                let frames = frames.clone();
                async move {
                    Response::builder()
                        .header("content-type", "text/event-stream; charset=utf-8")
                        .body(Body::from(frames))
                        .unwrap()
                }
            }),
        )
        .route(
            "/api/session/ses_live/message",
            get(move || {
                let message = native_message.clone();
                async move {
                    Json(
                        json!({"data":[message],"positions":{"msg_live":7},"cursor":{"next":null}}),
                    )
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move { axum::serve(listener, mock).await.unwrap() });
    let client =
        OpenCodeClient::from_credentials(endpoint.clone(), "test-password".into()).unwrap();
    let state = Arc::new(Mutex::new(Fragments::default()));
    read_feed(
        reqwest::Client::new().get(format!("{endpoint}/api/event")),
        "ses_live",
        &state,
        &mut None,
        None,
    )
    .await
    .unwrap();
    let live = LiveOutput {
        endpoint,
        session: "ses_live".into(),
        state,
        task: tokio::spawn(async {}),
    };
    let sampled = live.page(&client, "ses_live").await.unwrap();
    assert_eq!(sampled[0]["content"][0]["text"], "Zwischenstand ✓");
    assert_eq!(sampled[0]["content"][1]["state"]["status"], "running");
    assert!(factory_core::native_archive::NativeArchiveMessage::from_wire(&sampled[0]).is_ok());
    let (native, _) = client.archive_page("ses_live", None).await.unwrap();
    assert_eq!(native[0]["content"][0]["text"], "");
    assert_eq!(native[0]["content"][1], sampled[0]["content"][1]);
    server.abort();
}
