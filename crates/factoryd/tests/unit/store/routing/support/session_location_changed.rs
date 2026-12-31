#[cfg(test)]
fn session_location_changed(tx: &Transaction<'_>, command: &RunnerCommand) -> Result<bool> {
    let root = command.session_root().to_string();
    Ok(tx.query_row(
        &super::structured_storage::archive_header_query(
            "SELECT EXISTS(SELECT 1 FROM commands c
            LEFT JOIN command_agents ca ON ca.command_id=c.id
            JOIN archive_messages a ON a.command_id=c.id
            WHERE c.stream_id=$1
              AND COALESCE(ca.continuation_root,c.id)=$2
               AND a.location_switched)",
        ),
        params![command.stream_id.to_string(), root],
        |row| row.get(0),
    )?)
}
