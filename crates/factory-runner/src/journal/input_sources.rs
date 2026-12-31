use super::*;

impl Journal {
    pub fn input_source(
        &self,
        workspace: &Path,
        after: Option<CommandId>,
    ) -> Result<Option<Record>> {
        let path = workspace.to_str().context("Non-UTF8 input workspace")?;
        let id = self
            .db
            .query_row(
                "SELECT c.id FROM agent_executions e JOIN commands c ON c.id=e.command_id
            WHERE e.workspace_path=?1 AND c.inputs_purged=0 AND c.id>?2 ORDER BY c.id LIMIT 1",
                params![path, after.map(|v| v.to_string()).unwrap_or_default()],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        id.map(|id| storage::load_record_by_str(&self.db, &id))
            .transpose()
            .map(Option::flatten)
    }

    /// A chat only references files from its own native session. Filter before
    /// decoding records: unrelated prompts, images and archives can be large.
    pub(crate) fn session_input_source(
        &self,
        workspace: &Path,
        root: CommandId,
        after: Option<CommandId>,
    ) -> Result<Option<Record>> {
        let path = workspace.to_str().context("Non-UTF8 input workspace")?;
        let id = self.db.query_row("SELECT c.id FROM commands c
            JOIN command_inputs i ON i.command_id=c.id
            JOIN agent_executions e ON e.command_id=c.id
            WHERE c.stream_id=(SELECT stream_id FROM commands WHERE id=?1)
              AND (c.id=?1 OR i.agent_continuation_root=?1)
              AND e.workspace_path=?2 AND e.prompt_attempted=1 AND c.inputs_purged=0 AND c.id>?3
              AND (EXISTS(SELECT 1 FROM command_agent_attachments f WHERE f.command_id=c.id AND f.kind='file')
                OR EXISTS(SELECT 1 FROM agent_input_batches b WHERE b.command_id=c.id))
            ORDER BY c.id LIMIT 1",
            params![root.to_string(),path,after.map(|id|id.to_string()).unwrap_or_default()],
            |r|r.get::<_,String>(0)).optional()?;
        id.map(|id| storage::load_record_by_str(&self.db, &id))
            .transpose()
            .map(Option::flatten)
    }

    pub fn has_live_input_neighbor(&self, workspace: &Path, exclude: CommandId) -> Result<bool> {
        let path = workspace.to_str().context("Non-UTF8 input workspace")?;
        Ok(self.db.query_row("SELECT EXISTS(SELECT 1 FROM agent_executions e JOIN commands c ON c.id=e.command_id
            WHERE e.workspace_path=?1 AND c.id<>?2 AND c.inputs_purged=0
            AND (c.reported=0 OR NOT EXISTS(SELECT 1 FROM command_outcomes o WHERE o.command_id=c.id AND o.source='local')))",
            params![path,exclude.to_string()],|r|r.get(0))?)
    }

    // Chat streams have no terminal Intent. Their attachments remain available
    // for continuations until the explicit session purge or termination.
    const INPUT_CLEANUP: &'static str="FROM agent_executions e JOIN commands c ON c.id=e.command_id
        JOIN command_outcomes o ON o.command_id=c.id AND o.source='local'
        JOIN archive_cursors a ON a.command_id=c.id
        JOIN command_inputs i ON i.command_id=c.id
        WHERE c.reported=1 AND (a.finished=1 OR e.prompt_attempted=0)
          AND e.inputs_cleaned=0 AND e.input_prompt IS NOT NULL AND i.agent_role IS NOT 'direct'
          AND (EXISTS(SELECT 1 FROM command_agent_attachments f WHERE f.command_id=c.id AND f.kind='file')
            OR EXISTS(SELECT 1 FROM agent_input_batches b WHERE b.command_id=c.id))";

    pub fn input_cleanup_candidate(&self, now: u64) -> Result<Option<Record>> {
        let id: Option<String> = self
            .db
            .query_row(
                &format!(
                    "SELECT c.id {}
                  AND e.input_cleanup_after_ms<=?1
                  ORDER BY e.input_cleanup_after_ms,c.rowid,c.id LIMIT 1",
                    Self::INPUT_CLEANUP
                ),
                [executions::unsigned(now)],
                |r| r.get(0),
            )
            .optional()?;
        match id {
            Some(id) => storage::load_record_by_str(&self.db, &id),
            None => Ok(None),
        }
    }

    pub(crate) fn input_cleanup_deadline(&self) -> Result<Option<u64>> {
        Ok(self
            .db
            .query_row(
                &format!(
                    "SELECT min(e.input_cleanup_after_ms) {}",
                    Self::INPUT_CLEANUP
                ),
                [],
                |r| r.get::<_, Option<String>>(0),
            )?
            .map(|due| due.parse::<u64>())
            .transpose()?)
    }
}
