//! Native request failures retain operation and validation fields, never request
//! values, credentials, response bodies or arbitrary server error messages.
use reqwest::{Method, StatusCode};

#[derive(Debug)]
pub struct RequestFailure {
    pub status: StatusCode,
    pub method: Method,
    pub operation: String,
    pub validation: Vec<String>,
    pub rpc_code: Option<&'static str>,
}

impl RequestFailure {
    pub(crate) fn new(status: StatusCode, method: Method, path: &str, body: &[u8]) -> Self {
        let mut validation = vec![];
        let mut rpc_code = None;
        if let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) {
            rpc_code = match value["type"].as_str() {
                Some("rpc.unavailable") => Some("rpc.unavailable"),
                Some("rpc.invalid_input") => Some("rpc.invalid_input"),
                Some("rpc.method_not_found") => Some("rpc.method_not_found"),
                Some("rpc.invalid_output") => Some("rpc.invalid_output"),
                Some("rpc.internal") => Some("rpc.internal"),
                _ => None,
            };
            let issues = value.get("issues").or_else(|| value.pointer("/data/issues"));
            for issue in issues.and_then(|v| v.as_array()).into_iter().flatten().take(12) {
                let path = issue["path"].as_array().into_iter().flatten()
                    .filter_map(|v| v.as_str()).filter(|v| safe_token(v))
                    .take(8).collect::<Vec<_>>().join(".");
                let code = issue["code"].as_str().filter(|v| safe_token(v)).unwrap_or("invalid");
                validation.push(format!("{}: {code}", if path.is_empty() {"request"} else {&path}));
            }
        }
        Self { status, method, operation: path.split('?').next().unwrap_or("/api").into(), validation, rpc_code }
    }

    pub fn permanent(&self) -> bool {
        self.rpc_code != Some("rpc.unavailable")
            && self.status.is_client_error() && !matches!(self.status.as_u16(), 408 | 409 | 425 | 429)
    }

    /// Share bounded, credential-free diagnostics across native adapters.
    pub async fn check_response(mut response: reqwest::Response, method: Method, path: &str)
        -> Result<reqwest::Response, Self> {
        if response.status().is_success() {return Ok(response);}
        let status=response.status();
        let mut body=Vec::new();
        while let Ok(Some(chunk))=response.chunk().await {
            let remaining=8192_usize.saturating_sub(body.len());
            body.extend_from_slice(&chunk[..chunk.len().min(remaining)]);
            if body.len()==8192 {break;}
        }
        Err(Self::new(status,method,path,&body))
    }
}

fn safe_token(value: &str) -> bool {
    !value.is_empty() && value.len() <= 64
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

impl std::fmt::Display for RequestFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "OpenCode HTTP {} {} {}", self.status.as_u16(), self.method, self.operation)?;
        if let Some(code)=self.rpc_code {write!(f," [{code}]")?;}
        if !self.validation.is_empty() { write!(f, " ({})", self.validation.join(", "))?; }
        Ok(())
    }
}
impl std::error::Error for RequestFailure {}

#[test]
fn rejected_native_requests_identify_the_operation_without_echoing_secrets() {
    let error = RequestFailure::new(StatusCode::BAD_REQUEST, Method::POST,
        "/api/session/ses_test/agent?location[directory]=private",
        br#"{"message":"secret","issues":[{"path":["agent"],"code":"invalid_type","input":"secret","message":"secret"}]}"#);
    let text = error.to_string();
    assert!(text.contains("400 POST /api/session/ses_test/agent"));
    assert!(text.contains("agent: invalid_type"));
    assert!(!text.contains("secret") && !text.contains("private"));
    assert!(error.permanent());
    for status in [408, 409, 425, 429, 500, 502, 503] {
        assert!(!RequestFailure::new(StatusCode::from_u16(status).unwrap(), Method::POST, "/api/session", b"").permanent());
    }
}

#[test]
fn rpc_loading_is_transient_but_invalid_input_is_a_permanent_contract_error() {
    let path="/api/rpc/yoloforge.native-auth/bind?location[directory]=private";
    let unavailable=RequestFailure::new(StatusCode::BAD_REQUEST,Method::POST,path,
        br#"{"type":"rpc.unavailable","message":"secret","data":{"token":"secret"}}"#);
    assert!(!unavailable.permanent());
    assert!(unavailable.to_string().contains("[rpc.unavailable]"));
    let invalid=RequestFailure::new(StatusCode::BAD_REQUEST,Method::POST,path,
        br#"{"type":"rpc.invalid_input","message":"secret","data":{"issues":[{"path":["connection"],"code":"invalid_type"}]}}"#);
    assert!(invalid.permanent());
    assert!(invalid.to_string().contains("connection: invalid_type"));
    assert!(!invalid.to_string().contains("secret") && !invalid.to_string().contains("private"));
}
