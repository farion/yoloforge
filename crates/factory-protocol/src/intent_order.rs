#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveQueuedIntent {
    pub request_id: RequestId,
    pub expected_revision: Revision,
    pub intent: TicketId,
    /// None appends after the last currently waiting Intent.
    pub before: Option<TicketId>,
}
