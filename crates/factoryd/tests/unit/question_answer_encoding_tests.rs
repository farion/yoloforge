//! Exercise the real Rust clients and the same JSON extractor as answer_question,
//! without opening a database or starting a Factory.
use super::*;
use axum::{
    body::{to_bytes, Body},
    extract::FromRequest,
};
use serde_json::{json, Value};

fn original_question() -> Question {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../../shared/question-answer-utf8.json")).unwrap();
    serde_json::from_value(fixture["question"].clone()).unwrap()
}

#[tokio::test]
async fn stateless_yolo720_answer_ingress_preserves_utf8_and_rejects_latin1_bytes() {
    let question = original_question();
    let selected = question.external.payload["fields"][0]["options"][0]["value"].clone();
    assert_eq!(selected, "Standardlizenz bestätigen");
    assert_eq!(
        question.answer.as_ref().unwrap()["q0"],
        "Standardlizenz bestÃ¤tigen"
    );

    // Both the intact selection and already-damaged, valid UTF-8 input must
    // remain exactly as submitted. The server must not guess at custom text.
    for answer in [
        json!({"q0":selected}),
        question.answer.clone().unwrap(),
        json!({"q0":"ÄÖÜ äöü ß € 日本語"}),
    ] {
        let body = json!({"request_id":question.answer_request.unwrap(),"answer":answer});
        let bytes = serde_json::to_vec(&body).unwrap();
        let request = Request::builder()
            .method("POST")
            .uri(format!("/v1/questions/{}/answer", question.id))
            .header(axum::http::header::CONTENT_TYPE, "application/json")
            .body(Body::from(bytes))
            .unwrap();
        // This is the production handler's extractor/type, not a string
        // decoder selected by a test-only Content-Type heuristic.
        let Json(received) = Json::<AnswerQuestionWithImages>::from_request(request, &())
            .await
            .unwrap();
        assert_eq!(received.answer, answer);
        assert_eq!(received.request_id, question.answer_request.unwrap());
    }

    let body = json!({"request_id":question.answer_request.unwrap(),
        "answer":{"q0":"Standardlizenz bestätigen"}})
    .to_string();
    let mut latin1 = Vec::new();
    for character in body.chars() {
        latin1.push(u8::try_from(u32::from(character)).unwrap());
    }
    let request = Request::builder()
        .method("POST")
        .header(
            axum::http::header::CONTENT_TYPE,
            "application/json; charset=iso-8859-1",
        )
        .body(Body::from(latin1))
        .unwrap();
    assert!(Json::<AnswerQuestionWithImages>::from_request(request, &())
        .await
        .is_err());
    assert_eq!(original_question().answer, question.answer);
}

#[tokio::test]
async fn stateless_yolo720_rust_clients_send_selected_option_as_utf8() {
    let question = original_question();
    let selected = question.external.payload["fields"][0]["options"][0]["value"].clone();
    let (captured, mut requests) = tokio::sync::mpsc::channel(4);
    let routes = Router::new().route(
        "/v1/questions/{id}/answer",
        post(move |request: Request| {
            let captured = captured.clone();
            async move {
                let (parts, body) = request.into_parts();
                let bytes = to_bytes(body, 32768).await.unwrap();
                let Json(incoming) = Json::<AnswerQuestionWithImages>::from_request(
                    Request::from_parts(parts, Body::from(bytes.clone())),
                    &(),
                )
                .await
                .unwrap();
                captured
                    .send((bytes, incoming.answer.clone()))
                    .await
                    .unwrap();
                let mut reply = original_question();
                reply.answer = Some(incoming.answer);
                reply.answer_request = Some(incoming.request_id);
                // Deliberately use bare application/json, as the API did
                // before the explicit charset. Reqwest's JSON path is UTF-8
                // regardless; neither Rust client reproduces the corruption.
                Json(reply)
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    struct Stop(tokio::task::JoinHandle<()>);
    impl Drop for Stop {
        fn drop(&mut self) {
            self.0.abort();
        }
    }
    let _server = Stop(tokio::spawn(async move {
        axum::serve(listener, routes).await.unwrap()
    }));
    let client = factory_protocol::client::FactoryClient::new(
        &format!("http://{address}"),
        &"test-only".repeat(4),
    )
    .unwrap();
    let path = format!("/v1/questions/{}/answer", question.id);
    for answer in [json!({"q0":selected}), question.answer.clone().unwrap()] {
        let body = AnswerQuestion {
            request_id: RequestId::new(),
            legacy_revision: None,
            answer: answer.clone(),
        };
        // CLI/native client entry point.
        assert_eq!(
            client
                .answer_question(question.id, &body)
                .await
                .unwrap()
                .answer,
            Some(answer.clone())
        );
        // Desktop outbox entry point.
        let reply = client
            .management_request("POST", &path, &json!(body))
            .await
            .unwrap();
        assert_eq!(reply["answer"], answer);
        for _ in 0..2 {
            let (bytes, received) = requests.recv().await.unwrap();
            assert_eq!(received, answer);
            let wire: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(wire["answer"], answer);
        }
    }
    assert_eq!(original_question().answer, question.answer);
}
