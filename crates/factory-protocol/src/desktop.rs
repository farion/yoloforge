use super::*;
/// Volatile, authenticated request observation; not a persistent connection guarantee.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClientPresence {
    /// Client-measured HTTP round-trip time to the Factory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ping_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Operating system reported by this client, not the Factory host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operating_system: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol_version: Option<u16>,
    /// Address observed by the Factory; may be private or belong to a proxy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ip: Option<std::net::IpAddr>,
    /// Client-reported Internet route; informational only, independent of the observed address.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reported_internet: bool,
    pub id: String,
    pub name: String,
    pub device_id: Option<DeviceId>,
    pub observed_unix_ms: u64,
}

pub fn client_operating_system() -> &'static str {
    match std::env::consts::OS {
        "linux" => "Linux",
        "windows" => "Windows",
        "macos" => "macOS",
        "freebsd" => "FreeBSD",
        "openbsd" => "OpenBSD",
        "netbsd" => "NetBSD",
        os => os,
    }
}

#[cfg(test)]
mod client_presence_tests {
    use super::*;

    #[test]
    fn operating_system_is_backward_compatible_and_round_trips() {
        let mut client: ClientPresence = serde_json::from_value(serde_json::json!({
            "id": "desktop:test", "name": "Desktop", "device_id": null, "observed_unix_ms": 1
        })).unwrap();
        assert!(client.operating_system.is_none());
        assert!(serde_json::to_value(&client).unwrap().get("operating_system").is_none());
        client.operating_system = Some("Windows".into());
        let decoded: ClientPresence = serde_json::from_value(serde_json::to_value(client).unwrap()).unwrap();
        assert_eq!(decoded.operating_system.as_deref(), Some("Windows"));
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArchiveWindow {
    /// Deprecated compatibility field, always false. Positions arrive with
    /// message content; completed archives never need order-repair polling.
    #[serde(default)]
    pub order_pending: bool,
    pub status: Option<ArchiveStatus>,
    pub entries: Vec<ArchivedMessage>,
    /// Content revision sequence to stored conversation position. Legacy rows
    /// without a source key retain their stable first archive identity.
    /// `next_after` is an update cursor, not a conversation position.
    /// `next_before` is an opaque archive-message identity anchor.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub positions: std::collections::BTreeMap<u64, u64>,
    pub next_after: u64,
    pub next_before: Option<u64>,
    pub latest_sequence: u64,
    pub more_newer: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EventHistoryPage {
    /// Global log summaries, not complete domain event bodies. Payload includes
    /// only state, kind, agent_progress.phase and the historical runner_id.
    /// Original bodies remain available through the cursor-based /v1/events API.
    pub events: Vec<FactoryEvent>,
    pub next_before: Option<u64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TaskHistoryPage {
    pub entries: Vec<TaskHistoryEntry>,
    pub next_before: Option<u64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TaskHistoryEntry {
    pub sequence: u64,
    pub created_unix_ms: u64,
    pub message: String,
    pub level: TaskHistoryLevel,
    /// Recorded detail for the Integrator timeline, separate from the event headline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<CommandId>,
    /// Marks the dispatch, independently of subsequent execution results.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub factory_order: Option<FactoryOrderKind>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FactoryOrderKind {
    Prompt,
    Deterministic,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskHistoryLevel {
    Info,
    Success,
    Warning,
    Error,
}

pub const INTENT_CONTINUED_AFTER_FAILURE_NOTE: &str =
    "Orchestrator setzt den fehlgeschlagenen Intent in derselben Session fort.";

pub fn task_routing_level(note: &str) -> TaskHistoryLevel {
    if note == INTENT_CONTINUED_AFTER_FAILURE_NOTE {
        TaskHistoryLevel::Info
    } else if note.contains("fehlgeschlagen") || note.contains("fehlt ein Modell") || note.contains("Projektmodell fehlt")
        || note.contains("blockiert") || note.contains("nicht mehr verfuegbar")
    {
        TaskHistoryLevel::Error
    } else if note.starts_with("Orchestrator wartet:") || note.starts_with("Orchestrator: Intent verworfen.") || note.contains("abgebrochen")
        || note.starts_with("Orchestrator kann noch nicht starten")
        || note.starts_with("Wartet auf ")
        || note.starts_with("Fortsetzung wartet") || note.starts_with("Session wartet")
    {
        TaskHistoryLevel::Warning
    } else {
        TaskHistoryLevel::Info
    }
}

#[test]
fn continuing_a_failed_intent_is_informational() {
    assert_eq!(task_routing_level(INTENT_CONTINUED_AFTER_FAILURE_NOTE), TaskHistoryLevel::Info);
    assert_eq!(task_routing_level("Fortsetzung fehlgeschlagen"), TaskHistoryLevel::Error);
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AccessView {
    pub role: DeviceRole,
    pub device_id: Option<DeviceId>,
    pub runner_id: Option<RunnerId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OpenCodeInstance {
    /// Runner-scoped service identity, not a credential or connectable endpoint.
    pub id: String,
    pub runner_id: RunnerId,
    pub commands: Vec<CommandId>,
    pub observed_unix_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportInstances {
    pub instances: Vec<OpenCodeInstance>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Notification {
    pub id: u64,
    pub project_id: Option<ProjectId>,
    pub command_id: Option<CommandId>,
    pub question_id: Option<QuestionId>,
    pub ticket_id: Option<TicketId>,
    pub title: String,
    pub kind: String,
    pub created_unix_ms: u64,
    pub read: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NotificationPage {
    pub entries: Vec<Notification>,
    pub unread: u64,
    pub next_before: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarkNotifications {
    pub request_id: RequestId,
    /// Exact IDs, never mark future events as read implicitly.
    pub ids: Vec<u64>,
    pub read: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarkAllNotifications {
    pub request_id: RequestId,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NotificationReadReceipt {
    pub unread: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationReadQuery {
    pub ids: Vec<u64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NotificationReadState {
    pub id: u64,
    pub read: bool,
}
