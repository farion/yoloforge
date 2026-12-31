impl Journal {
    #[cfg(test)]
    pub(crate) fn statistics_cursor(&self, session: &str) -> Result<u64> {
        let value: Option<String> = self
            .db
            .query_row(
                "SELECT after_sequence FROM statistics_sessions WHERE session_id=?1",
                [session],
                |r| r.get(0),
            )
            .optional()?;
        value
            .map(|value| value.parse().map_err(Into::into))
            .unwrap_or(Ok(0))
    }

    #[cfg(test)]
    pub(crate) fn statistics_flushed(
        &self,
        command: &RunnerCommand,
        session: &str,
        parent: Option<&str>,
        after: u64,
    ) -> Result<()> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis() as u64;
        self.write(|tx|{
            tx.execute("INSERT INTO statistics_sessions(session_id,command_id,parent_session_id,source_order,after_sequence,caught_up_ms)
                VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(session_id) DO UPDATE SET
                after_sequence=MAX(statistics_sessions.after_sequence,excluded.after_sequence),
                caught_up_ms=MAX(statistics_sessions.caught_up_ms,excluded.caught_up_ms)",
                params![session,command.id.to_string(),parent,unsigned(command.created_unix_ms),unsigned(after),unsigned(now)])?;
            Ok(())
        })
    }
}
