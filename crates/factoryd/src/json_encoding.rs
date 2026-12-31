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
    if response
        .headers()
        .get(CONTENT_TYPE)
        .is_some_and(|value| value.as_bytes().eq_ignore_ascii_case(b"application/json"))
    {
        response.headers_mut().insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/json; charset=utf-8"),
        );
    }
    response
}

#[cfg(test)]
#[path = "../tests/unit/json_encoding/tests.rs"]
mod tests;
