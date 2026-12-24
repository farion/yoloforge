//! Declare the encoding of JSON bytes before clients turn option values into answers.
use axum::{
    http::{header::CONTENT_TYPE, HeaderValue},
    response::Response,
};

pub(super) async fn response(mut response: Response) -> Response {
    // Axum Json and our pre-encoded desktop responses emit UTF-8 but only label
    // it application/json. Legacy HTTP text clients (notably Windows
    // PowerShell) can otherwise decode those bytes as Latin-1, then submit the
    // mojibake as a perfectly valid UTF-8 answer. Do not repair stored text or
    // inspect/buffer response bodies; make the wire encoding explicit instead.
    if response.headers().get(CONTENT_TYPE).is_some_and(|value|
        value.as_bytes().eq_ignore_ascii_case(b"application/json"))
    {
        response.headers_mut().insert(CONTENT_TYPE,
            HeaderValue::from_static("application/json; charset=utf-8"));
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::to_bytes, http::StatusCode, response::IntoResponse, Json};
    use serde_json::{json, Value};

    #[tokio::test]
    async fn stateless_json_encoding_http_roundtrip_preserves_selected_option() {
        let label = "Standardlizenz bestätigen";
        let routes = axum::Router::new()
            .route("/form", axum::routing::get(|| async {
                Json(json!({"fields":[{"key":"q0", "options":[
                    {"label":"Standardlizenz bestätigen","value":"Standardlizenz bestätigen"}
                ]}]}))
            }))
            .route("/answer", axum::routing::post(
                |Json(answer): Json<factory_protocol::AnswerQuestionWithImages>| async move {
                    Json(answer.answer)
                }))
            .layer(axum::middleware::map_response(response));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, routes).await.unwrap() });
        struct Stop(tokio::task::JoinHandle<()>);
        impl Drop for Stop { fn drop(&mut self) { self.0.abort(); } }
        let _server = Stop(server);
        let client = reqwest::Client::new();
        let form = client.get(format!("http://{address}/form")).send().await.unwrap();
        let content_type = form.headers()[CONTENT_TYPE].to_str().unwrap().to_owned();
        let form: Value = serde_json::from_str(
            &legacy_text(&content_type, &form.bytes().await.unwrap())).unwrap();
        let reply = client.post(format!("http://{address}/answer")).json(&json!({
            "request_id":factory_core::RequestId::new(),
            "answer":{"q0":form["fields"][0]["options"][0]["value"]}
        })).send().await.unwrap();
        assert_eq!(reply.status(), StatusCode::OK);
        let content_type = reply.headers()[CONTENT_TYPE].to_str().unwrap().to_owned();
        let answer: Value = serde_json::from_str(
            &legacy_text(&content_type, &reply.bytes().await.unwrap())).unwrap();
        assert_eq!(answer, json!({"q0":label}));
    }

    // Models a possible legacy HTTP text-client fallback, not JSON's UTF-8
    // default or the identified sender of the historical YOLO-720 answer.
    fn legacy_text(content_type: &str, body: &[u8]) -> String {
        if content_type.contains("charset=utf-8") {
            String::from_utf8(body.to_vec()).unwrap()
        } else {
            body.iter().map(|byte| char::from(*byte)).collect()
        }
    }

    #[tokio::test]
    async fn stateless_json_option_answer_roundtrip_declares_utf8() {
        let label = "Standardlizenz bestätigen";
        let payload = json!({"fields":[{"key":"q0", "options":[{"label":label,"value":label}]}]});
        // Establish what this particular legacy decoder does with a bare JSON
        // header. This is a compatibility regression, not caller attribution.
        let original = Json(payload.clone()).into_response();
        let original_type = original.headers()[CONTENT_TYPE].to_str().unwrap().to_owned();
        let original_body = to_bytes(original.into_body(), usize::MAX).await.unwrap();
        let misread: Value = serde_json::from_str(&legacy_text(&original_type, &original_body)).unwrap();
        assert_eq!(misread["fields"][0]["options"][0]["value"], "Standardlizenz bestÃ¤tigen");

        // Both normal Json handlers and pre-encoded desktop/context handlers
        // must advertise the same encoding without changing a single byte.
        for original in [
            Json(payload.clone()).into_response(),
            ([(CONTENT_TYPE, "application/json")], original_body.clone()).into_response(),
        ] {
            let fixed = response(original).await;
            let content_type = fixed.headers()[CONTENT_TYPE].to_str().unwrap().to_owned();
            assert_eq!(content_type, "application/json; charset=utf-8");
            let body = to_bytes(fixed.into_body(), usize::MAX).await.unwrap();
            assert_eq!(body, original_body);
            let form: Value = serde_json::from_str(&legacy_text(&content_type, &body)).unwrap();
            let answer = json!({"q0":form["fields"][0]["options"][0]["value"]});
            let request = serde_json::to_vec(&answer).unwrap();
            let received: Value = serde_json::from_slice(&request).unwrap();
            assert_eq!(received, json!({"q0":label}));
        }
    }

    #[tokio::test]
    async fn stateless_json_encoding_preserves_status_headers_and_original_text() {
        let original = (StatusCode::BAD_REQUEST, [("x-request-id", "original")],
            Json(json!({"message":"ÄÖÜ äöü ß € 日本語", "original":"bestÃ¤tigen"}))).into_response();
        let fixed = response(original).await;
        assert_eq!(fixed.status(), StatusCode::BAD_REQUEST);
        assert_eq!(fixed.headers()["x-request-id"], "original");
        assert_eq!(fixed.headers()[CONTENT_TYPE], "application/json; charset=utf-8");
        let body = to_bytes(fixed.into_body(), usize::MAX).await.unwrap();
        let value: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["message"], "ÄÖÜ äöü ß € 日本語");
        assert_eq!(value["original"], "bestÃ¤tigen");
    }

    #[tokio::test]
    async fn stateless_json_encoding_leaves_non_json_responses_untouched() {
        for content_type in [None, Some("text/event-stream"), Some("application/octet-stream"),
            Some("text/html; charset=utf-8"), Some("application/json; charset=utf-8")]
        {
            let mut original = vec![0, 0xff, 0xc3, 0xa4].into_response();
            if let Some(content_type) = content_type {
                original.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
            } else {
                original.headers_mut().remove(CONTENT_TYPE);
            }
            let fixed = response(original).await;
            assert_eq!(fixed.headers().get(CONTENT_TYPE).map(|v|v.to_str().unwrap()), content_type);
            assert_eq!(to_bytes(fixed.into_body(), usize::MAX).await.unwrap().as_ref(), &[0, 0xff, 0xc3, 0xa4]);
        }
    }
}
