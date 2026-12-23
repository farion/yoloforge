use factory_core::{CommandId, RequestId};
use serde::{Deserialize, Serialize};

pub const LIMIT: usize = 2 * 1024 * 1024;
pub const CHUNK_SIZE: usize = 512 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Request {
    pub target: String,
    #[serde(default)]
    pub offset: Option<u64>,
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub id: RequestId,
    pub command: CommandId,
    pub request: Request,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Preview {
    Text { content: String },
    Image { name: String, mime: String, data: String },
    File { name: String, bytes: u64 },
    Download { data: String, bytes: u64, version: String },
    RunnerUnavailable,
    WorkspaceUnavailable,
    FileUnavailable,
    TooLarge,
    NotText,
}

// Match explicit local Markdown destinations, not external URLs or anchors.
pub fn is_local(target: &str) -> bool {
    if target.is_empty()
        || target.len() > 4096
        || target.chars().any(char::is_control)
        || target.starts_with(['#', '?'])
        || target.starts_with("//")
        || target.starts_with("\\\\")
    {
        return false;
    }
    if target
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("file:"))
    {
        return true;
    }
    let first = target
        .split(['/', '\\', '#', '?'])
        .next()
        .unwrap_or_default();
    !first.contains(':')
        || (first.len() == 2
            && first.as_bytes()[0].is_ascii_alphabetic()
            && first.ends_with(':')
            && target[2..].starts_with(['/', '\\']))
}

#[test]
fn classifies_only_local_destinations() {
    for target in [
        "docs/report.md#L1",
        "README.md",
        "./a:b",
        "/tmp/a",
        "file:///tmp/a",
        "C:\\work\\a.md",
    ] {
        assert!(is_local(target), "{target}");
    }
    for target in [
        "https://example.com/a",
        "mailto:a@b",
        "//host/share",
        "\\\\host\\share",
        "#overview",
        "javascript:alert(1)",
        "",
    ] {
        assert!(!is_local(target), "{target}");
    }
}
