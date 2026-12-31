/// Questions come from the durable snapshot, not optional native tool output.
/// Keep them with their execution, even offline or before any archive arrives.
pub fn transcript_rows(
    entries: Vec<(CommandId, std::sync::Arc<ArchivedMessage>)>,
    snapshot: Option<&factory_protocol::Snapshot>,
    root: CommandId,
    selected: Option<CommandId>,
) -> Vec<TranscriptRow> {
    transcript_rows_with_history(entries, snapshot, root, selected, &BTreeMap::new())
}
